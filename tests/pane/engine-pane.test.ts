// The whole pane over `cctop serve` (#76): one engine per open pane, closed
// with it, replaced after a reload and a session change, and the pane as
// before wherever the engine is not there.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { fakeEngine, fakeOn, hostReload, paneRender, type FakeChild, type FakeEngine, type ProcessScript } from './harness';
import { renderToText } from './render';
import { whole } from './slices';
import { QUERY_FIXTURES, fixture } from './fixture';
import { chartsRenderer, probeCharts, register } from '../../plugin/hooks/pane';
import { imagePlan, instantiateCharts, type ChartRenderer, type Drawn } from '../../plugin/hooks/charts';
import { DETAILS } from '../../plugin/hooks/model';
import { ACT_ID } from '../../plugin/hooks/views/act';
import { maxTurnsFor, overviewOf, pictureJobs } from '../../plugin/hooks/views/overview-charts';
import { coachJobs, coachPageOf } from '../../plugin/hooks/views/coach-page';
import { pageJobs, pageOf } from '../../plugin/hooks/views/overview-page';
import { LEASE_TEXT, pollText, serveArgv } from '../../plugin/hooks/engine';

const SURFACE = { columns: 160, bodyColumns: 72 };
const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const MANIFEST = '/plugins/cctop/.claude-plugin/plugin.json';
const manifest = readFileSync(join(__dirname, '..', '..', '..', 'plugin', '.claude-plugin', 'plugin.json'), 'utf8');

const VERBS = ['summary', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const help = (verbs: readonly string[]): string => `Commands:\n${verbs.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

function binaryScripts(verbs: readonly string[] = VERBS): Record<string, ProcessScript> {
  const scripts: Record<string, ProcessScript> = { 'cctop --version': ok('cctop 0.12.0\n'), 'cctop query --help': ok(help(verbs)) };
  for (const verb of QUERY_FIXTURES) scripts[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  scripts[`cctop query coach --snooze A23 --session ${SESSION} --surface pane`] = ok(JSON.stringify({ ...fixture<Record<string, unknown>>('coach'), next: null, snooze: 'A23 snoozed for 5 turns' }));
  return scripts;
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

// The engine's hello and a first round from the fixtures, of the verbs the pane asks.
function serve(child: FakeChild, verbs: readonly string[] = VERBS): void {
  child.out(`${JSON.stringify({ kind: 'hello', schema: 1, version: '0.12.0', verbs })}\n`);
  const answers = Object.fromEntries(verbs.map((v) => [v, fixture(v as (typeof QUERY_FIXTURES)[number])]));
  child.out(`${JSON.stringify({ kind: 'round', seq: 1, ms: 30, answers, errors: {}, answered: verbs })}\n`);
}

type Boot = {
  verbs?: readonly string[];
  children?: ((argv: string[]) => 'accept' | Error) | null;
  env?: Record<string, string>;
  store?: Record<string, unknown>;
  $?: FakeEngine;
};

function boot(opts: Boot = {}) {
  const $ =
    opts.$ ??
    fakeEngine({
      now: T0,
      env: { HOME: '/home/user', ...opts.env },
      process: binaryScripts(opts.verbs),
      store: opts.store,
      files: { [MANIFEST]: manifest },
      children: opts.children === null ? undefined : (opts.children ?? (() => 'accept')),
    });
  const { on, dispatch } = fakeOn($, { surface: SURFACE });
  register(on, {});
  const start = () => dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
  const command = (args = '') => dispatch('command.run', { command: 'cctop-pane', args, origin: 'person' });
  const turnStart = () => dispatch('turn.start', { text: 'hi', turnId: 't1' }, () => ({ turnId: 't1' }));
  const render = () => dispatch<RenderElement>('ui.render', paneRender('cctop', 80));
  const marker = () => JSON.parse($.fs.files.get(MARKER) ?? 'null') as Record<string, unknown> | null;
  const queries = () => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] !== '--help' && argv[2] !== 'config');
  const opened = () => $.children?.opened ?? [];
  return { $, dispatch, start, command, turnStart, render, marker, queries, opened };
}

async function openPane(b: ReturnType<typeof boot>) {
  await b.start();
  await settle();
  await b.command();
  await settle();
  await settle();
}

test('an open pane starts one engine; closing stops it; reopening starts a fresh one', async () => {
  const b = boot();
  await openPane(b);
  assert.equal(b.opened().length, 1);
  assert.deepEqual(b.opened()[0]?.argv, serveArgv(SESSION));
  serve(b.opened()[0] as FakeChild);
  await settle();
  await settle();
  assert.deepEqual(b.marker()?.feed, { kind: 'engine' });
  await b.command('close');
  await settle();
  assert.equal(b.opened()[0]?.closed, true);
  await b.command();
  await settle();
  await settle();
  assert.equal(b.opened().length, 2);
  assert.equal(b.opened()[1]?.closed, false);
  assert.deepEqual(b.queries(), [], 'no cctop query process');
});

test('a reload ends the old engine and the restored pane opens a new one', async () => {
  const b = boot({ store: { pane: { open: true, view: 'overview' } } });
  await b.start();
  await settle();
  await settle();
  assert.equal(b.opened().length, 1, 'the restored pane opened the engine');
  serve(b.opened()[0] as FakeChild);
  await settle();
  hostReload(b.$);
  const again = boot({ $: b.$ });
  assert.equal(b.$.clock.pending(), 0, 'the old copy left no timer');
  await again.start();
  await settle();
  await settle();
  assert.equal(b.opened().length, 2);
  assert.equal(b.opened()[0]?.closed, true);
  assert.equal(b.opened()[1]?.closed, false);
  assert.deepEqual(b.queries(), []);
});

test('/clear (a new id at the next turn) replaces the engine', async () => {
  const b = boot();
  await openPane(b);
  serve(b.opened()[0] as FakeChild);
  await settle();
  b.$.session.scripted.id = 'new-id';
  await b.turnStart();
  await settle();
  await settle();
  assert.equal(b.opened()[0]?.closed, true);
  assert.deepEqual(b.opened().at(-1)?.argv, serveArgv('new-id'));
  assert.equal(b.opened().at(-1)?.closed, false);
});

test('a session id that changes while idle is followed within one interval', async () => {
  const b = boot();
  await openPane(b);
  serve(b.opened()[0] as FakeChild);
  await settle();
  // /resume, /branch or /rewind between turns: no turn starts.
  b.$.session.scripted.id = 'resumed-id';
  for (let i = 0; i < 10; i++) {
    b.$.clock.tick(1000);
    await settle();
  }
  await settle();
  assert.equal(b.opened()[0]?.closed, true);
  assert.deepEqual(b.opened().at(-1)?.argv, serveArgv('resumed-id'));
});

test('with the engine unavailable the pane behaves as before', async () => {
  const polled = boot({ children: null });
  await openPane(polled);
  const text = renderToText(await polled.render(), 80);
  assert.ok(polled.queries().length > 0);
  const causes: [string, Boot, string, (b: ReturnType<typeof boot>) => Promise<void>][] = [
    ['no process.open', { children: null }, 'no process.open', async () => {}],
    ['CCTOP_PANE_ENGINE=off', { env: { CCTOP_PANE_ENGINE: 'off' } }, 'off', async () => {}],
    ['open rejects', { children: () => new Error('spawn ENOENT') }, 'no serve', async () => {}],
    [
      'exit 2 before hello',
      {},
      'no serve',
      async (b) => {
        const child = b.opened()[0] as FakeChild;
        child.err("error: unrecognized subcommand 'serve'\n");
        child.exit(2);
        await settle();
        await settle();
        await settle();
      },
    ],
  ];
  for (const [name, opts, why, drive] of causes) {
    const b = boot(opts);
    await openPane(b);
    await drive(b);
    // The fallback's first round: --help, then the verbs.
    for (let i = 0; i < 5; i++) await settle();
    assert.deepEqual(renderToText(await b.render(), 80), text, name);
    assert.deepEqual(b.marker()?.feed, { kind: 'poll', why }, name);
    assert.ok(b.queries().length > 0, `${name}: polled`);
  }
});

test('the lease goes out every heartbeat while open, hidden too, and stops when closed', async () => {
  const b = boot();
  await openPane(b);
  const child = b.opened()[0] as FakeChild;
  serve(child);
  await settle();
  const leases = () => child.sent.filter((t) => t === LEASE_TEXT).length;
  const minute = async () => {
    for (let i = 0; i < 60; i++) {
      b.$.clock.tick(1000);
      await settle();
    }
  };
  let before = leases();
  await minute();
  assert.equal(leases() - before, 6, 'open');
  // Hidden behind /diff: no render comes, the pane counts as hidden.
  b.$.ui.shown = () => false;
  before = leases();
  await minute();
  assert.equal(leases() - before, 6, 'hidden');
  await b.command('close');
  await settle();
  before = leases();
  await minute();
  assert.equal(leases() - before, 0, 'closed');
});

test('a snooze on the Advisor page asks the engine for that page too (#93)', async () => {
  const verbs = [...VERBS, 'advisor-page'];
  const b = boot({ verbs });
  b.$.process.script[`cctop query coach --snooze A32 --session ${SESSION} --surface pane`] = ok(JSON.stringify({ ...fixture<Record<string, unknown>>('coach'), snooze: 'A32 snoozed for 5 turns' }));
  await openPane(b);
  const child = b.opened()[0] as FakeChild;
  serve(child, verbs);
  await settle();
  await b.command('advisor');
  await settle();
  await b.render();
  b.$.ui.press('advisor-page-snooze');
  await settle();
  await settle();
  assert.ok(child.sent.includes(pollText(['coach', 'advisor-page'], true)), child.sent.join(''));
});

test('a snooze asks the engine for the coach afresh', async () => {
  const b = boot();
  await openPane(b);
  const child = b.opened()[0] as FakeChild;
  serve(child);
  await settle();
  await b.command('coach');
  await settle();
  await b.render();
  b.$.ui.press('coach-page-why');
  await settle();
  await b.render();
  b.$.ui.press('coach-next-A23-0');
  await settle();
  await b.render();
  b.$.ui.press('coach-next-A23-snooze');
  await settle();
  await settle();
  assert.ok(b.$.process.calls.some((a) => a.includes('--snooze') && a.includes('A23')), JSON.stringify(b.$.process.calls));
  assert.ok(child.sent.includes(pollText(['coach'], true)), child.sent.join(''));
});

// -- #77: the charts from the engine ----------------------------------------

const CHART_VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const CHART_HELP = `Commands:\n${CHART_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n      --columns <COLUMNS>  The asker's width\n      --palette <PALETTE>  The background\n`;
const BODY = 105;
type RawChart = { id: string; spec: { kind: string; series: { points: { y: number }[] }[] }; bar?: { kind: string }; drawn?: Drawn; bar_drawn?: Drawn };
type RawOverview = { charts: RawChart[]; page: { charts: RawChart[] } };

/** Fixture B's overview as a binary with `--columns 105` answers it, and the same without its drawings (what the engine's answer carries). */
function cols105(): { full: RawOverview; bare: RawOverview; drawn: Map<string, Drawn> } {
  const full = fixture<RawOverview>('overview-cols105-b');
  const drawn = new Map<string, Drawn>();
  const bare = JSON.parse(JSON.stringify(full)) as RawOverview;
  for (const c of [...bare.charts, ...bare.page.charts]) {
    if (c.drawn) drawn.set(c.drawn.key, c.drawn);
    if (c.bar_drawn) drawn.set(c.bar_drawn.key, c.bar_drawn);
    delete c.drawn;
    delete c.bar_drawn;
  }
  return { full, bare, drawn };
}

let localP: Promise<ChartRenderer> | null = null;
/** A renderer of the test's own: the engine's stand-in, apart from the pane's. */
function local(): Promise<ChartRenderer> {
  localP ??= (async () => {
    const bytes = readFileSync(join(__dirname, '..', '..', '..', 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return instantiateCharts(await wa.compile(bytes));
  })();
  return localP;
}

function chartsBoot(env: Record<string, string>, opts: { children?: Boot['children'] } = {}) {
  const { full } = cols105();
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(CHART_HELP),
    'cctop query config': ok(JSON.stringify({ schema: 1, pane: { charts: 'auto' } })),
    [`cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns ${BODY} --palette dark`]: ok(JSON.stringify(full)),
  };
  for (const verb of CHART_VERBS.filter((v) => v !== 'overview')) {
    process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb === 'dashboard' ? 'dashboard-b' : (verb as (typeof QUERY_FIXTURES)[number]))));
  }
  const $ = fakeEngine({
    now: T0,
    env: { HOME: '/home/user', ...env },
    process,
    files: { [MANIFEST]: manifest },
    children: opts.children === undefined ? () => 'accept' : (opts.children ?? undefined),
  });
  const surface = { columns: 200, bodyColumns: BODY };
  const { on, dispatch } = fakeOn($, { surface });
  register(on, {});
  const advance = async (ms: number) => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await settle();
  };
  const render = () => dispatch<RenderElement>('ui.render', paneRender('cctop', surface.columns, { bodyColumns: surface.bodyColumns }));
  const open = async () => {
    await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/p' }));
    for (let i = 0; i < 4; i++) await settle();
    await dispatch('command.run', { command: 'cctop-pane', args: 'overview', origin: 'person' });
    for (let i = 0; i < 4; i++) await settle();
    await render();
    await advance(1);
  };
  const child = () => $.children?.opened.at(-1) as FakeChild;
  const wants = () => child().sent.filter((t) => t.startsWith('{"want"')).map((t) => (JSON.parse(t) as { want: Record<string, unknown> }).want);
  const hello = (draws: string[] | undefined, palettes: string[] | null = draws ? ['dark', 'light'] : null) =>
    child().out(`${JSON.stringify({ kind: 'hello', schema: 1, version: '0.12.0', verbs: CHART_VERBS, ...(draws ? { draws } : {}), ...(palettes ? { palettes } : {}) })}\n`);
  let seq = 0;
  const round = (answers: Record<string, unknown>, extra: Record<string, unknown> = {}) => {
    seq += 1;
    child().out(`${JSON.stringify({ kind: 'round', seq, ms: 20, answers, errors: {}, answered: Object.keys(answers), ...extra })}\n`);
  };
  /** Every other verb's answer from the fixtures, and the overview as `overview`. */
  const answers = (overview: unknown) => {
    const out: Record<string, unknown> = { overview };
    for (const verb of CHART_VERBS.filter((v) => v !== 'overview')) out[verb] = fixture(verb === 'dashboard' ? 'dashboard-b' : (verb as (typeof QUERY_FIXTURES)[number]));
    return out;
  };
  return { $, surface, dispatch, advance, render, open, child, wants, hello, round, answers };
}

const chartNodes = (tree: unknown, type: string): { props?: Record<string, unknown> }[] => {
  const out: { props?: Record<string, unknown> }[] = [];
  const walk = (n: unknown) => {
    if (n === null || typeof n !== 'object') return;
    if (Array.isArray(n)) return n.forEach(walk);
    const node = n as { type?: unknown; props?: Record<string, unknown>; children?: unknown };
    if (node.type === type && typeof node.props?.key === 'string' && /^(page|chart)-(context|cost|cache|tools|spend|cost_per_turn|tool_calls)(-bar)?$/.test(node.props.key as string)) out.push(node);
    walk(node.children);
    walk(node.props?.children);
  };
  walk(whole(tree as RenderElement));
  return out;
};

test('with an engine that draws, the want carries the width and, for pictures, the cell', async () => {
  const cells = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await cells.open();
  cells.hello(['cells', 'png']);
  await cells.advance(1);
  assert.deepEqual(
    [cells.wants().at(-1)?.columns, cells.wants().at(-1)?.cell, cells.wants().at(-1)?.frames],
    [BODY, null, 0],
  );
  const pictures = chartsBoot({ TERM_PROGRAM: 'ghostty' });
  await pictures.open();
  pictures.hello(['cells', 'png']);
  await pictures.advance(1);
  pictures.round(pictures.answers(cols105().bare));
  await pictures.advance(1);
  await pictures.advance(1);
  assert.deepEqual(pictures.wants().at(-1)?.cell, { w: 16, h: 32 }, 'the cell, once a charts pass read it');
  const old = chartsBoot({ TERM_PROGRAM: 'ghostty' });
  await old.open();
  old.hello(undefined);
  await old.advance(1);
  assert.equal(old.wants().at(-1)?.columns, null, 'an engine that does not draw is asked for no drawing');
});

test('a probe deny that turns pictures into cells tells the engine at once, not at its next line', async () => {
  const b = chartsBoot({ KITTY_WINDOW_ID: '1', TMUX: '/tmp/tmux-1/default,1,0' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  b.round(b.answers(cols105().bare));
  await b.advance(1);
  await b.advance(1);
  assert.deepEqual(b.wants().at(-1)?.cell, { w: 16, h: 32 }, 'pictures first');
  const sent = b.wants().length;
  Object.assign(b.$.ui.blitAnswer, { deny: 'the Image draws its alt' });
  await probeCharts(b.$, 'cctop', 'ctx', 'iVBORw0KGgo=');
  await b.advance(1);
  await b.advance(1);
  assert.equal(b.wants().length, sent + 1, 'one want more, with no engine line between');
  assert.equal(b.wants().at(-1)?.cell, null, 'the engine is asked for cells');
});

test('the want carries no width while the overview is not shown', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  assert.equal(b.wants().at(-1)?.columns, BODY);
  await b.dispatch('command.run', { command: 'cctop-pane', args: 'coach', origin: 'person' });
  for (let i = 0; i < 4; i++) await settle();
  await b.advance(5000);
  const last = b.wants().at(-1);
  assert.ok(!(last?.verbs as string[]).includes('overview'), 'the overview is not asked');
  assert.equal(last?.columns, null, 'nor its width');
});

test('engine cells: the pane mounts the engine\'s cells and calls no wasm', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY, cell: null } });
  await b.advance(1);
  await b.advance(1);
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
  const rasters = chartNodes(await b.render(), 'Raster');
  assert.equal(rasters.length, 4);
  for (const r of rasters) assert.equal(r.props?.cells, drawn.get(r.props?.key as string)?.cells, String(r.props?.key));
  assert.deepEqual(b.$.process.calls.filter((a) => a[2] === 'overview'), [], 'no query process for the overview');
});

/** The Coach page the TUI's snapshot of 105 columns is drawn from, in a coach answer, and its charts as the engine draws them. */
async function coach105(): Promise<{ answer: Record<string, unknown>; pictures: Record<string, Drawn> }> {
  const answer = { ...fixture<Record<string, unknown>>('coach'), page: fixture<Record<string, unknown>>('coach-page-rows').coach_page_fresh_105 };
  const r = await local();
  const jobs = coachJobs(coachPageOf(answer)!, BODY);
  return { answer, pictures: Object.fromEntries(jobs.map((j) => [j.key, { key: j.key, cols: j.cols, rows: j.rows, palette: 'dark' as const, cells: r.cells(j.spec, j.cols, j.rows)! }])) };
}
const coachRasters = (b: ReturnType<typeof chartsBoot>, tree: unknown) => {
  const out: unknown[] = [];
  const walk = (n: unknown): void => {
    if (n === null || typeof n !== 'object') return;
    if (Array.isArray(n)) return n.forEach(walk);
    const node = n as { type?: unknown; props?: Record<string, unknown>; children?: unknown };
    if (node.type === 'Raster' && String(node.props?.key).startsWith('coach-')) out.push(node.props?.cells);
    walk(node.children);
  };
  walk(tree);
  return out;
};

test('the coach asks for its own charts, and the Overview for its own again', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  const { answer, pictures } = await coach105();
  const answers = { ...b.answers(bare), coach: answer };
  b.round(answers, { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY, cell: null, palette: 'dark', body: null } });
  await b.advance(1);
  assert.equal(b.wants().at(-1)?.body, null);
  const go = async (view: string) => {
    await b.dispatch('command.run', { command: 'cctop-pane', args: view, origin: 'person' });
    for (let i = 0; i < 4; i++) await settle();
    await b.render();
    await b.advance(300);
  };
  await go('coach');
  const want = b.wants().at(-1);
  assert.deepEqual([want?.columns, want?.body, (want?.verbs as string[]).includes('overview')], [BODY, 'coach', false]);
  // Before the engine drew them: empty boxes, and no wasm call.
  assert.deepEqual(coachRasters(b, await b.render()), []);
  b.round({ coach: answer }, { pictures, drawnFor: { columns: BODY, cell: null, palette: 'dark', body: 'coach' } });
  await b.advance(1);
  await b.advance(300);
  assert.deepEqual(coachRasters(b, await b.render()), [pictures['coach-cost']!.cells, pictures['coach-after']!.cells]);
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
  // An age that moved: the page is drawn again, no picture is sent.
  const blits = b.$.ui.blits?.length ?? 0;
  const page = answer.page as { tests: { text: string } };
  b.round({ coach: { ...answer, page: { ...page, tests: { ...page.tests, text: '5m ago, 3 edits since' } } } }, { pictures: {}, drawnFor: { columns: BODY, cell: null, palette: 'dark', body: 'coach' } });
  await b.advance(300);
  assert.ok(renderToText(await b.render(), BODY).some((l) => l.includes('5m ago, 3 edits since')));
  assert.equal(b.$.ui.blits?.length ?? 0, blits);
  // Behind `Why?` there are no charts to draw.
  b.$.ui.press('coach-page-why');
  await settle();
  await b.render();
  b.round({});
  await b.advance(1);
  assert.equal(b.wants().at(-1)?.columns, null);
  // A snooze from the page asks for the page of this width.
  await go('coach');
  assert.equal(b.wants().at(-1)?.body, 'coach', 'asked for by name, the coach is its page');
  await b.render();
  b.$.ui.press('coach-page-snooze');
  await settle();
  const argv = b.$.process.calls.find((c) => c.includes('--snooze'));
  assert.deepEqual(argv?.slice(-6), ['--columns', String(BODY), '--palette', 'dark', '--body', 'coach']);
  await go('overview');
  assert.deepEqual([b.wants().at(-1)?.body, (b.wants().at(-1)?.verbs as string[]).includes('overview')], [null, true]);
});

/** The engine's pictures at 16 × 32 px a cell: PNGs for the planned boxes, cells for the rest, drawn by the test's own renderer. */
async function enginePictures(bare: RawOverview, columns: number): Promise<Record<string, Drawn>> {
  const r = await local();
  const jobs = pageJobs(pageOf(bare)!, columns);
  const plan = imagePlan(jobs, 'image', { w: 16, h: 32 });
  const out: Record<string, Drawn> = {};
  for (const j of jobs) {
    out[j.key] = plan.has(j.key)
      ? { key: j.key, cols: j.cols, rows: j.rows, palette: 'dark', png: r.png(j.spec, j.cols, j.rows, { w: 16, h: 32 })!, cell: { w: 16, h: 32 } }
      : { key: j.key, cols: j.cols, rows: j.rows, palette: 'dark', cells: r.cells(j.spec, j.cols, j.rows)! };
  }
  return out;
}

test('engine pictures: Ghostty mounts the engine\'s PNGs, no wasm call, each sent once', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'ghostty', CCTOP_PANE_TRACE: '1' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare } = cols105();
  b.round(b.answers(bare));
  await b.advance(1);
  await b.advance(1);
  const pictures = await enginePictures(bare, BODY);
  b.round({}, { pictures, drawnFor: { columns: BODY, cell: { w: 16, h: 32 } } });
  await b.advance(1);
  await b.advance(1);
  const tree = await b.render();
  for (let i = 0; i < 4; i++) await settle();
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
  const images = chartNodes(tree, 'Image');
  assert.ok(images.length > 0);
  for (const img of images) assert.equal((img.props?.source as { png: string }).png, pictures[img.props?.key as string]?.png, String(img.props?.key));
  const sends = b.$.ui.logs.filter((l) => l.startsWith('cctop: send '));
  const keys = sends.map((l) => l.split(' ')[3]);
  assert.equal(new Set(keys).size, keys.length, `each picture sent once: ${keys.join(', ')}`);
  assert.equal(keys.length, images.length);
});

test('a round that changes one picture draws that one alone, in one render, and not its frames', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY, cell: null } });
  await b.advance(1);
  await b.advance(1);
  await b.render();
  const cost = drawn.get('page-cost')!;
  // Another drawing of the same size stands for a changed cost chart.
  const moved = { ...cost, cells: (await local()).cells({ ...bare.page.charts.find((c) => c.id === 'cost')!.spec, kind: 'pills' }, cost.cols, cost.rows)! };
  await b.advance(300);
  const asked = b.$.ui.invalidates['ui.render'] ?? 0;
  // #80's in-between frames ride along: the pane does not draw them yet.
  b.round({}, { pictures: { 'page-cost': { ...moved, frames: [cost.cells, moved.cells] } }, drawnFor: { columns: BODY, cell: null } });
  await b.advance(1);
  await b.advance(1);
  await b.advance(300);
  assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'one render: the final cells, no frame');
  assert.equal(b.$.ui.blits.length, 0);
  for (const r of chartNodes(await b.render(), 'Raster')) {
    const key = r.props?.key as string;
    assert.equal(r.props?.cells, key === 'page-cost' ? moved.cells : drawn.get(key)?.cells, key);
  }
  assert.equal(chartsRenderer()?.renders, 0);
});

test('until the engine drew for this width and cell, the wasm is not called', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY - 1, cell: null } });
  await b.advance(1);
  await b.advance(1);
  assert.equal(chartsRenderer()?.renders, 0);
  assert.equal(chartNodes(await b.render(), 'Raster').length, 0, 'nothing drawn for another width');
  b.round({}, { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY, cell: null } });
  await b.advance(1);
  await b.advance(1);
  assert.equal(chartNodes(await b.render(), 'Raster').length, 4, 'mounted once drawn for this width');
  assert.equal(chartsRenderer()?.renders, 0);
});

test('engine cells: the charts behind every number are drawn, and the page again on the way back', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  const page = Object.fromEntries([...drawn].filter(([key]) => key.startsWith('page-')));
  const drawnFor = (body: string | null) => ({ columns: BODY, cell: null, palette: 'dark', body });
  b.round(b.answers(bare), { pictures: page, drawnFor: drawnFor(null) });
  await b.advance(1);
  await b.advance(1);
  const mounted = async () => new Map(chartNodes(await b.render(), 'Raster').map((r) => [String(r.props?.key), r.props?.cells]));
  assert.deepEqual([...(await mounted()).keys()].sort(), Object.keys(page).sort());
  const r = await local();
  for (const [press, body] of [['1', 'context'], ['3', 'cache'], ['4', 'cost'], ['6', 'tools']] as const) {
    b.$.ui.press(`page-open-${press}`);
    await b.advance(1);
    assert.equal(b.wants().at(-1)?.body, body, 'the engine is asked for that body');
    // The engine's own drawing of what is behind the number.
    const pictures = Object.fromEntries(pictureJobs(overviewOf(bare)!, BODY, undefined, DETAILS[body]).map((j) => [j.key, { key: j.key, cols: j.cols, rows: j.rows, palette: 'dark', cells: r.cells(j.spec, j.cols, j.rows)! }]));
    assert.ok(Object.keys(pictures).length > 0);
    b.round({}, { pictures, drawnFor: drawnFor(body) });
    await b.advance(1);
    await b.advance(1);
    const shown = await mounted();
    assert.deepEqual([...shown.keys()].sort(), Object.keys(pictures).sort(), `${press}: its charts are on screen`);
    for (const [key, cells] of shown) assert.equal(cells, pictures[key]?.cells, key);
    b.$.ui.press('page-back');
    await b.advance(1);
    b.round({}, { pictures: page, drawnFor: drawnFor(null) });
    await b.advance(1);
    await b.advance(1);
    assert.deepEqual([...(await mounted()).keys()].sort(), Object.keys(page).sort(), `${press}: back on the page`);
  }
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
});

test('an engine without draws: the wasm draws as before', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(undefined);
  await b.advance(1);
  const { bare } = cols105();
  b.round(b.answers(bare));
  await b.advance(1);
  await b.advance(1);
  assert.equal(chartsRenderer()?.renders, pageJobs(pageOf(bare)!, BODY).length);
});

// A binary between #77 and #78 draws, in dark only, and refuses `--palette`.
for (const theme of ['dark', 'light']) {
  test(`an engine that draws but names no palettes, ${theme} theme: the wasm draws, and no query says --palette`, async () => {
    const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
    b.$.config.theme = theme;
    await b.open();
    b.hello(['cells', 'png'], null);
    await b.advance(1);
    const { bare } = cols105();
    b.round(b.answers(bare));
    await b.advance(1);
    await b.advance(1);
    assert.equal(b.wants().at(-1)?.columns, null, 'asked for no drawing');
    assert.equal(b.wants().at(-1)?.palette, theme);
    assert.equal(chartsRenderer()?.renders, pageJobs(pageOf(bare)!, BODY).length);
    assert.equal(chartNodes(await b.render(), 'Raster').length, 4);
    assert.deepEqual(b.$.process.calls.filter((a) => a.includes('--palette')), []);
  });
}

test('polling pictures, a settled resize reads the overview again only for cells or new turns', async () => {
  assert.equal(maxTurnsFor(BODY + 2), maxTurnsFor(BODY), 'the same turns fit');
  const resized = async (env: Record<string, string>) => {
    const b = chartsBoot(env, { children: null });
    await b.open();
    await b.advance(1000);
    const asked = () => b.$.process.calls.filter((a) => a[2] === 'overview').length;
    const before = asked();
    b.surface.bodyColumns = BODY + 2;
    await b.render();
    await b.advance(400);
    await b.advance(1000);
    return asked() - before;
  };
  assert.equal(await resized({ TERM_PROGRAM: 'ghostty' }), 0, 'pictures: the wasm draws them, no process');
  assert.equal(await resized({ TERM_PROGRAM: 'Apple_Terminal' }), 1, 'cells: drawn by cctop at the new width');
});

test('the engine exits: the poll fallback asks --columns and still calls no wasm in cell mode', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  b.child().exit(1);
  for (let i = 0; i < 6; i++) await settle();
  await b.advance(1);
  await b.advance(10_000);
  await b.advance(1);
  const asked = b.$.process.calls.filter((a) => a[2] === 'overview').map((a) => a.join(' '));
  assert.ok(asked.includes(`cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns ${BODY} --palette dark`), asked.join('\n'));
  assert.equal(chartsRenderer()?.renders, 0);
  assert.equal(chartNodes(await b.render(), 'Raster').length, 4);
});

// -- #78: the charts follow Claude Code's dark or light theme --------------

const paletteNow = (b: ReturnType<typeof chartsBoot>) => (JSON.parse(b.$.fs.files.get(MARKER)!) as { charts?: { palette?: string } }).charts?.palette;

test('the want and the marker carry the theme\'s side; auto, no row and a failed read are dark', async () => {
  const cases: [string | undefined, boolean, string][] = [
    ['light', false, 'light'],
    ['light-daltonized', false, 'light'],
    ['dark', false, 'dark'],
    ['auto', false, 'dark'],
    [undefined, false, 'dark'],
    ['light', true, 'dark'],
  ];
  for (const [theme, fail, want] of cases) {
    const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
    b.$.config.theme = theme;
    b.$.config.fail = fail;
    await b.open();
    b.hello(['cells', 'png']);
    await b.advance(1);
    const name = `${theme}${fail ? ', unreadable' : ''}`;
    assert.equal(b.wants().at(-1)?.palette, want, name);
    assert.equal(paletteNow(b), want, name);
    const lines = b.$.ui.logs.filter((l) => l.includes('theme'));
    assert.equal(lines.length, fail ? 1 : 0, `${name}: ${lines.join('\n')}`);
  }
});

test('/theme: the answer of the change counts, not the list, which still has the old theme', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  const dark = Object.fromEntries(drawn);
  b.round(b.answers(bare), { pictures: dark, drawnFor: { columns: BODY, cell: null, palette: 'dark' } });
  await b.advance(1);
  await b.advance(1);
  await b.render();
  // Refused, and another row: nothing moves.
  const sent = b.wants().length;
  const denied = await b.dispatch('config.set', { key: 'theme', value: 'light', previous: 'dark' }, () => ({ deny: 'managed' }));
  assert.deepEqual(denied, { deny: 'managed' });
  await b.dispatch('config.set', { key: 'verbose', value: true, previous: false }, () => ({ value: true }));
  await b.advance(1);
  assert.equal(b.wants().length, sent);
  // Taken: the list still says dark.
  const result = await b.dispatch('config.set', { key: 'theme', value: 'light', previous: 'dark' }, () => ({ value: 'light' }));
  assert.deepEqual(result, { value: 'light' }, 'passed on as it was');
  await b.advance(1);
  assert.equal(b.$.config.theme, 'dark');
  assert.equal(b.wants().at(-1)?.palette, 'light', 'the engine is told at once');
  assert.equal(paletteNow(b), 'light');
  // What the engine drew for a dark pane stays on screen, and nothing more of it is drawn.
  const other = { ...dark, 'page-cost': { ...dark['page-cost']!, cells: 'DARKAGAIN' } };
  b.round({}, { pictures: other, drawnFor: { columns: BODY, cell: null, palette: 'dark' } });
  await b.advance(1);
  await b.advance(1);
  const cellsOf = async () => new Map(chartNodes(await b.render(), 'Raster').map((r) => [r.props?.key as string, r.props?.cells]));
  assert.equal((await cellsOf()).get('page-cost'), dark['page-cost']!.cells);
  // The light round is.
  const r = await local();
  const light: Record<string, Drawn> = {};
  for (const j of pageJobs(pageOf(bare)!, BODY)) light[j.key] = { key: j.key, cols: j.cols, rows: j.rows, palette: 'light', cells: r.cells(j.spec, j.cols, j.rows, 'light')! };
  b.round({}, { pictures: light, drawnFor: { columns: BODY, cell: null, palette: 'light' } });
  await b.advance(1);
  await b.advance(1);
  for (const [key, cells] of await cellsOf()) assert.equal(cells, light[key]?.cells, key);
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
});

test('a pane opened again reads the theme again: another session may have changed it', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  assert.equal(paletteNow(b), 'dark');
  await b.dispatch('command.run', { command: 'cctop-pane', args: 'close', origin: 'person' });
  b.$.config.theme = 'light';
  await b.dispatch('command.run', { command: 'cctop-pane', args: 'overview', origin: 'person' });
  for (let i = 0; i < 6; i++) await settle();
  assert.equal(paletteNow(b), 'light');
});

// -- #108: the words and the charts of one answer in one tree ----------------

/** What the terminal shows: a tree is painted at the surface's next frame, after its hook returned; cells swapped in before that are painted over by it. */
function screenOf(b: ReturnType<typeof chartsBoot>) {
  let next: unknown = null;
  let words: string[] = [];
  let cells = new Map<string, unknown>();
  const trees: { words: string; cost: unknown }[] = [];
  b.$.ui.renderListeners.push(() => {
    setTimeout(() => void b.render().then((tree) => (next = tree)), 0);
  });
  const blit = b.$.ui.blit;
  b.$.ui.blit = async (args) => {
    const { key, cells: swapped } = args as { key: string; cells?: string };
    if (cells.has(key)) cells.set(key, swapped);
    return blit(args);
  };
  return {
    frame() {
      if (next === null) return;
      words = renderToText(next as RenderElement, BODY);
      cells = new Map(chartNodes(next, 'Raster').map((r) => [r.props?.key as string, r.props?.cells]));
      trees.push({ words: words.join('\n'), cost: cells.get('page-cost') });
      next = null;
    },
    shows: (text: string) => words.some((l) => l.includes(text)),
    cells: (key: string) => cells.get(key),
    trees,
  };
}

/** Fixture B's overview after one more dollar: another figure, and the cost chart drawn anew at the same box. */
async function grown(): Promise<{ full: RawOverview; bare: RawOverview; cost: Drawn }> {
  const cost = cols105().drawn.get('page-cost')!;
  const spec = { ...cols105().bare.page.charts.find((c) => c.id === 'cost')!.spec, kind: 'pills' };
  const moved: Drawn = { ...cost, cells: (await local()).cells(spec as never, cost.cols, cost.rows)! };
  assert.notEqual(moved.cells, cost.cells);
  const after = (o: RawOverview): RawOverview => JSON.parse(JSON.stringify(o).replaceAll('$18.75', '$19.75')) as RawOverview;
  const { full, bare } = cols105();
  const next = after(full);
  next.page.charts.find((c) => c.id === 'cost')!.drawn = moved;
  return { full: next, bare: after(bare), cost: moved };
}

for (const feed of ['engine', 'poll'] as const) {
  test(`${feed}: an append's words and charts reach the screen in one tree`, async () => {
    const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' }, feed === 'poll' ? { children: null } : {});
    const s = screenOf(b);
    await b.open();
    const { bare, drawn } = cols105();
    const drawnFor = { columns: BODY, cell: null, palette: 'dark', body: null };
    if (feed === 'engine') {
      b.hello(['cells', 'png']);
      await b.advance(1);
      b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor });
    }
    for (let i = 0; i < 3; i++) await b.advance(300);
    s.frame();
    assert.ok(s.shows('$18.75'), 'the page before');
    assert.equal(s.cells('page-cost'), drawn.get('page-cost')!.cells);
    const next = await grown();
    const [asked, seen] = [b.$.ui.invalidates['ui.render'] ?? 0, s.trees.length];
    if (feed === 'engine') {
      b.round({ overview: next.bare }, { pictures: { 'page-cost': next.cost }, drawnFor });
      for (let i = 0; i < 8; i++) await settle();
    } else {
      b.$.process.script[`cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns ${BODY} --palette dark`] = ok(JSON.stringify(next.full));
      const reads = () => b.$.process.calls.filter((a) => a[2] === 'overview').length;
      const before = reads();
      for (let i = 0; i < 110 && reads() === before; i++) await b.advance(100);
      assert.ok(reads() > before, 'the idle poll');
      for (let i = 0; i < 8; i++) await b.advance(0);
    }
    // The refresh of the charts, then the surface's frame.
    await b.advance(1);
    s.frame();
    await b.advance(300);
    s.frame();
    assert.ok(s.shows('$19.75'), 'the new words');
    assert.equal(s.cells('page-cost'), next.cost.cells, 'and the new chart beside them');
    for (const t of s.trees.slice(seen)) assert.equal(t.cost === next.cost.cells, t.words.includes('$19.75'), 'no tree of new words beside an old chart');
    if (feed === 'engine') assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'one render for the answer');
    assert.equal(b.$.ui.blits.length, 0, 'nothing is swapped into a tree that may not be mounted');
    // The same answer again: nothing is asked for, nothing drawn.
    const quiet = b.$.ui.invalidates['ui.render'] ?? 0;
    if (feed === 'engine') b.round({}, { pictures: {}, drawnFor });
    await b.advance(11_000);
    assert.equal(b.$.ui.invalidates['ui.render'] ?? 0, quiet, 'idle');
  });
}

test('words do not wait for a drawing that has not come', async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  b.round(b.answers(bare), { pictures: Object.fromEntries(drawn), drawnFor: { columns: BODY, cell: null, palette: 'dark', body: null } });
  for (let i = 0; i < 3; i++) await b.advance(300);
  const asked = b.$.ui.invalidates['ui.render'] ?? 0;
  // The answer is new, its drawings are still for another width.
  b.round({ overview: (await grown()).bare }, { pictures: {}, drawnFor: { columns: BODY - 1, cell: null, palette: 'dark', body: null } });
  await b.advance(1);
  await b.advance(1);
  await b.advance(300);
  assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1);
  assert.ok(renderToText(await b.render(), BODY).some((l) => l.includes('$19.75')));
  assert.equal(chartsRenderer()?.renders, 0, 'no wasm call');
});

for (const held of ['its charts are drawn', 'a redraw held back by the last one']) test(`a pane closed before ${held} still redraws the act dialog`, async () => {
  const b = chartsBoot({ TERM_PROGRAM: 'Apple_Terminal' });
  await b.open();
  b.hello(['cells', 'png']);
  await b.advance(1);
  const { bare, drawn } = cols105();
  const drawnFor = { columns: BODY, cell: null, palette: 'dark', body: null };
  // The card of a `cctop` without the Coach page: the one that opens the dialog.
  const nudge = { id: 'A38', class: 'NOW', name: 'Failing in a loop', headline: '3 fails in a row', body: 'Stop the turn.', evidence: [], fix_prompt: null, actions: [], foot: '' };
  b.round({ ...b.answers(bare), coach: { ...fixture<Record<string, unknown>>('coach'), page: undefined, nudge } }, { pictures: Object.fromEntries(drawn), drawnFor });
  for (let i = 0; i < 3; i++) await b.advance(300);
  await b.dispatch('command.run', { command: 'cctop-pane', args: 'coach', origin: 'person' });
  for (let i = 0; i < 3; i++) await b.advance(300);
  await b.render();
  b.$.ui.press('coach-now-act');
  await b.advance(300);
  assert.equal(b.$.ui.opens.filter((o) => o.id === ACT_ID).length, 1, 'the dialog is open');
  await b.dispatch('command.run', { command: 'cctop-pane', args: 'overview', origin: 'person' });
  for (let i = 0; i < 3; i++) await b.advance(300);
  const next = await grown();
  if (held !== 'its charts are drawn') {
    // A redraw just now: the answer's own waits out the gap between two.
    b.round({ overview: next.bare }, { pictures: { 'page-cost': next.cost }, drawnFor });
    for (let i = 0; i < 8; i++) await settle();
    await b.advance(1);
  }
  const asked = b.$.ui.invalidates['ui.render'] ?? 0;
  if (held === 'its charts are drawn') {
    b.round({ overview: next.bare }, { pictures: { 'page-cost': next.cost }, drawnFor });
    for (let i = 0; i < 8; i++) await settle();
  } else {
    b.round({ overview: bare }, { pictures: Object.fromEntries(drawn), drawnFor });
    for (let i = 0; i < 8; i++) await settle();
    await b.advance(1);
  }
  assert.equal(b.$.ui.invalidates['ui.render'] ?? 0, asked, 'the redraw waits');
  await b.dispatch('ui.close', { id: 'cctop' }, () => ({}));
  await b.advance(300);
  assert.equal((b.$.ui.invalidates['ui.render'] ?? 0) - asked, 1, 'the dialog is drawn with the answer');
});
