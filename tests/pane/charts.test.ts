import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ProcessRunResult } from 'claude-code';
import { fakeEngine, fakeOn, type ProcessScript } from './harness';
import { probeCharts, register } from '../../plugin/hooks/pane';
import {
  chartCells,
  chartsChoice,
  chartsMarker,
  decideCharts,
  instantiateCharts,
  ITERM_PICTURES,
  needsProbe,
  probeOf,
  startCharts,
  toBase64,
  type ChartsEnv,
  type ChartsMode,
  type ChartsWhy,
  type Probe,
} from '../../plugin/hooks/charts';

// US-006: the decision (a pure table), the wasm wrapper on the real
// charts.wasm, and the pane's wiring: one compile, the marker's `charts`,
// the failure path that draws the query's cells.

const root = join(__dirname, '..', '..', '..');

type Row = [string, ChartsEnv, Probe, { itermPictures?: boolean }, ChartsMode, ChartsWhy];

test('the allowlist: pictures only in kitty and Ghostty (and local iTerm2 until #78), cells everywhere else', () => {
  const table: Row[] = [
    // Known picture terminals, by their own variable or by TERM (which ssh forwards).
    ['kitty', { kitty: true, term: 'xterm-kitty' }, 'unknown', {}, 'image', 'terminal'],
    ['kitty over SSH', { term: 'xterm-kitty' }, 'unknown', {}, 'image', 'terminal'],
    ['Ghostty', { termProgram: 'ghostty', term: 'xterm-ghostty' }, 'unknown', {}, 'image', 'terminal'],
    ['Ghostty over SSH', { term: 'xterm-ghostty' }, 'unknown', {}, 'image', 'terminal'],
    // tmux: only kitty outside, and the probe has the last word.
    ['kitty inside tmux', { kitty: true, tmux: true, termProgram: 'tmux', term: 'tmux-256color' }, 'unknown', {}, 'image', 'terminal'],
    ['kitty inside tmux, probe drew it', { kitty: true, tmux: true, termProgram: 'tmux', term: 'tmux-256color' }, 'ok', {}, 'image', 'terminal'],
    ['kitty inside tmux, probe drew the alt', { kitty: true, tmux: true, termProgram: 'tmux', term: 'tmux-256color' }, 'denied', {}, 'cells', 'probe'],
    // iTerm2: local only, and only while the switch is on.
    ['local iTerm2, switch on', { termProgram: 'iTerm.app', term: 'xterm-256color' }, 'unknown', { itermPictures: true }, 'image', 'terminal'],
    ['local iTerm2, switch off (#78)', { termProgram: 'iTerm.app', term: 'xterm-256color' }, 'unknown', { itermPictures: false }, 'cells', 'terminal'],
    ['iTerm2 over SSH', { term: 'xterm-256color' }, 'unknown', {}, 'cells', 'unknown'],
    ['iTerm2 inside tmux', { termProgram: 'tmux', tmux: true, term: 'tmux-256color' }, 'unknown', {}, 'cells', 'multiplexer'],
    // Everything else: cells, nothing tried.
    ['WezTerm', { termProgram: 'WezTerm', term: 'xterm-256color' }, 'unknown', {}, 'cells', 'unknown'],
    ['Alacritty', { term: 'alacritty' }, 'unknown', {}, 'cells', 'unknown'],
    ['Warp', { termProgram: 'WarpTerminal', term: 'xterm-256color' }, 'unknown', {}, 'cells', 'unknown'],
    ['Zed', { termProgram: 'zed', term: 'xterm-256color' }, 'unknown', {}, 'cells', 'unknown'],
    ['JetBrains', { term: 'xterm-256color' }, 'unknown', {}, 'cells', 'unknown'],
    ['Windows Terminal', { term: 'xterm-256color' }, 'unknown', {}, 'cells', 'unknown'],
    ['Terminal.app', { termProgram: 'Apple_Terminal', term: 'xterm-256color' }, 'unknown', {}, 'cells', 'terminal'],
    ['VS Code', { termProgram: 'vscode', term: 'xterm-256color' }, 'unknown', {}, 'cells', 'terminal'],
    ['Ghostty inside tmux', { termProgram: 'tmux', tmux: true, term: 'tmux-256color' }, 'unknown', {}, 'cells', 'multiplexer'],
    ['Ghostty inside a tmux that kept TERM_PROGRAM', { termProgram: 'ghostty', tmux: true }, 'unknown', {}, 'cells', 'multiplexer'],
    ['zellij in Ghostty', { zellij: true, termProgram: 'ghostty', term: 'xterm-ghostty' }, 'unknown', {}, 'cells', 'multiplexer'],
    ['zellij in kitty', { zellij: true, kitty: true }, 'unknown', {}, 'cells', 'multiplexer'],
    ['screen in kitty', { screen: true, kitty: true, term: 'screen' }, 'unknown', {}, 'cells', 'multiplexer'],
    ['unknown', {}, 'unknown', {}, 'cells', 'unknown'],
    ['an unknown terminal stays cells whatever a probe said', {}, 'ok', {}, 'cells', 'unknown'],
    // The override and the config beat every step.
    ['override image in screen', { override: 'image', screen: true, kitty: true }, 'unknown', {}, 'image', 'override'],
    ['override image in tmux', { override: 'image', tmux: true, termProgram: 'tmux' }, 'unknown', {}, 'image', 'override'],
    ['override image beats a denied probe', { override: 'image', tmux: true, kitty: true }, 'denied', {}, 'image', 'override'],
    ['override cells in kitty', { override: 'cells', kitty: true }, 'unknown', {}, 'cells', 'override'],
    ['config image in WezTerm', { config: 'image', termProgram: 'WezTerm' }, 'unknown', {}, 'image', 'config'],
    ['override auto falls to config cells', { override: 'auto', config: 'cells', termProgram: 'ghostty' }, 'unknown', {}, 'cells', 'config'],
    ['config typo pictures in Ghostty', { config: 'pictures', termProgram: 'ghostty' }, 'unknown', {}, 'image', 'terminal'],
  ];
  for (const [name, env, probe, opts, mode, why] of table) {
    assert.deepEqual(chartsChoice(env, probe, opts), { mode, why }, name);
    assert.equal(decideCharts(env, probe, opts), mode, name);
  }
});

test('ITERM_PICTURES is on until #78 ships', () => {
  assert.equal(ITERM_PICTURES, true);
  const local: ChartsEnv = { termProgram: 'iTerm.app', term: 'xterm-256color' };
  assert.deepEqual(chartsChoice(local, 'unknown'), chartsChoice(local, 'unknown', { itermPictures: ITERM_PICTURES }), 'the default follows the constant');
});

test('needsProbe: only pictures inside tmux, until the answer is known', () => {
  const kittyTmux: ChartsEnv = { kitty: true, tmux: true, termProgram: 'tmux' };
  assert.equal(needsProbe({ env: kittyTmux, probe: 'unknown', wasm: 'ok' }), true);
  assert.equal(needsProbe({ env: { override: 'image', tmux: true }, probe: 'unknown', wasm: 'ok' }), true, 'a forced image in tmux probes too');
  assert.equal(needsProbe({ env: { termProgram: 'ghostty' }, probe: 'unknown', wasm: 'ok' }), false, 'Ghostty outside tmux is known');
  assert.equal(needsProbe({ env: { override: 'image' }, probe: 'unknown', wasm: 'ok' }), false, 'a forced image outside tmux');
  assert.equal(needsProbe({ env: { tmux: true, termProgram: 'tmux' }, probe: 'unknown', wasm: 'ok' }), false, 'cells in tmux');
  assert.equal(needsProbe({ env: { override: 'cells', tmux: true, kitty: true }, probe: 'unknown', wasm: 'ok' }), false, 'forced cells');
  assert.equal(needsProbe({ env: kittyTmux, probe: 'ok', wasm: 'ok' }), false, 'answered: ok');
  assert.equal(needsProbe({ env: kittyTmux, probe: 'denied', wasm: 'ok' }), false, 'answered: denied');
  assert.equal(needsProbe({ env: kittyTmux, probe: 'unknown', wasm: 'failed' }), false, 'no wasm, no pictures');
});

test('chartsChoice says which step decided; a failed wasm leaves cells', () => {
  assert.equal(chartsChoice({ override: 'cells' }, 'unknown').why, 'override');
  assert.equal(chartsChoice({ config: 'image' }, 'unknown').why, 'config');
  assert.equal(chartsChoice({ termProgram: 'ghostty' }, 'unknown').why, 'terminal');
  assert.equal(chartsChoice({ zellij: true }, 'unknown').why, 'multiplexer');
  assert.equal(chartsChoice({ tmux: true }, 'unknown').why, 'multiplexer');
  assert.deepEqual(chartsChoice({}, 'unknown'), { mode: 'cells', why: 'unknown' });
  assert.deepEqual(chartsChoice({ termProgram: 'WezTerm' }, 'unknown'), { mode: 'cells', why: 'unknown' }, 'WezTerm is not on the list');
  assert.deepEqual(chartsChoice({ kitty: true, tmux: true }, 'denied'), { mode: 'cells', why: 'probe' });
  assert.deepEqual(chartsMarker({ env: { termProgram: 'ghostty' }, probe: 'unknown', wasm: 'failed' }), { mode: 'cells', why: 'wasm', wasm: 'failed' });
  assert.deepEqual(chartsMarker({ env: { kitty: true, tmux: true }, probe: 'denied', wasm: 'ok', fix: 'tmux-passthrough' }), {
    mode: 'cells',
    why: 'probe',
    wasm: 'ok',
    fix: 'tmux-passthrough',
  });
});

test('a blit that names a deny is the probe failing', () => {
  assert.equal(probeOf({}), 'ok');
  assert.equal(probeOf({ deny: 'the Image is drawing its alt' }), 'denied');
  assert.equal(probeOf({ deny: 'no placeholder images' }), 'denied');
  assert.equal(probeOf({ deny: 'tmux holds images back', fix: 'tmux-passthrough' }), 'denied');
  // A deny that says nothing of the terminal leaves the probe to the next draw.
  assert.equal(probeOf({ deny: 'nothing of this plugin is mounted there' }), 'unknown', 'not mounted');
  assert.equal(probeOf({ deny: 'no-surface: no surface is attached' }), 'unknown', 'no surface');
  assert.equal(probeOf({ deny: 'the size is not the mounted one' }), 'unknown', 'another size');
});

test('toBase64 is standard padded base64', () => {
  for (const n of [0, 1, 2, 3, 4, 5, 255]) {
    const bytes = Uint8Array.from({ length: n }, (_, i) => (i * 37 + 11) & 255);
    const text = toBase64(bytes);
    assert.match(text, /^[A-Za-z0-9+/]*={0,2}$/);
    assert.equal(text.length, Math.ceil(n / 3) * 4, `${n} bytes: padded`);
    assert.deepEqual([...Buffer.from(text, 'base64')], [...bytes], `${n} bytes round trip`);
  }
});

type PocFixture = { name: string; cols: number; rows: number; spec: { kind: string } };
const poc: PocFixture[] = JSON.parse(readFileSync(join(root, 'crates', 'cctop-charts', 'tests', 'fixtures', 'poc.json'), 'utf8'));

async function realModule(): Promise<WebAssembly.Module> {
  const $ = fakeEngine();
  return $.wasm.compile('./charts.wasm');
}

test('the wrapper draws every chart kind as a PNG and as Raster cells through the real wasm', async () => {
  const renderer = await instantiateCharts(await realModule());
  for (const f of poc) {
    const png = renderer.png(f.spec, f.cols, f.rows, 1);
    assert.ok(png !== null, `${f.name}: png`);
    assert.deepEqual([...Buffer.from(png, 'base64').slice(0, 4)], [0x89, 0x50, 0x4e, 0x47], f.name);
    const cells = renderer.cells(f.spec, f.cols, f.rows);
    assert.equal(cells?.length, f.cols * f.rows * 16, `${f.name}: cells`);
  }
  assert.equal(renderer.png({ kind: 'not-a-chart' }, 10, 2, 1), null, 'an unknown kind is refused, not thrown');
});

const FALLBACK = { cols: 3, rows: 1, cells: 'AAAA' };

test('chartCells: the wasm at the size asked for, the query\'s cells when it cannot', async () => {
  const renderer = await instantiateCharts(await realModule());
  const f = poc[0]!;
  const drawn = chartCells(renderer, { spec: f.spec, fallback_cells: FALLBACK }, f.cols, f.rows);
  assert.deepEqual([drawn.cols, drawn.rows], [f.cols, f.rows]);
  assert.notEqual(drawn.cells, FALLBACK.cells);
  assert.deepEqual(chartCells(null, { spec: f.spec, fallback_cells: FALLBACK }, f.cols, f.rows), FALLBACK);
  assert.deepEqual(chartCells(renderer, { spec: { kind: 'nope' }, fallback_cells: FALLBACK }, 9, 9), FALLBACK);
});

test('startCharts: a module that will not compile is logged once and answered, not thrown', async () => {
  const logs: string[] = [];
  const out = await startCharts(() => Promise.reject(new Error('CompileError: bad magic')), (t) => logs.push(t));
  assert.equal(out.wasm, 'failed');
  assert.equal(out.renderer, null);
  assert.equal(logs.length, 1);
  assert.match(logs[0] ?? '', /bad magic/);
});

// -- the pane's wiring ---------------------------------------------------

const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

async function boot(opts: { env?: Record<string, string>; config?: string; wasm?: 'real' | 'fail' }) {
  const process: Record<string, ProcessScript> = { 'cctop --version': opts.config === undefined ? new Error('ENOENT') : ok('cctop 0.9.0\n') };
  if (opts.config !== undefined) process['cctop query config'] = ok(JSON.stringify({ schema: 1, pane: { charts: opts.config } }));
  const $ = fakeEngine({ env: { HOME: '/home/user', ...opts.env }, process, wasm: opts.wasm });
  const { on, dispatch } = fakeOn($, {});
  register(on, {});
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  await settle();
  await settle();
  const marker = () => (JSON.parse($.fs.files.get(MARKER) ?? 'null') as { charts?: Record<string, string> } | null)?.charts;
  return { $, marker };
}

test('session.start compiles ./charts.wasm once and the marker says what was decided', async () => {
  const { $, marker } = await boot({ env: { TERM_PROGRAM: 'ghostty' } });
  assert.deepEqual($.wasm.compiles, ['./charts.wasm']);
  assert.deepEqual(marker(), { mode: 'image', why: 'terminal', wasm: 'ok' });
});

test('the marker follows the order: CCTOP_PANE_CHARTS, config, terminal', async () => {
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'ghostty', CCTOP_PANE_CHARTS: 'cells' }, config: 'image' })).marker(), { mode: 'cells', why: 'override', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'ghostty' }, config: 'cells' })).marker(), { mode: 'cells', why: 'config', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'Apple_Terminal' } })).marker(), { mode: 'cells', why: 'terminal', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { KITTY_WINDOW_ID: '3' } })).marker(), { mode: 'image', why: 'terminal', wasm: 'ok' });
  assert.deepEqual((await boot({})).marker(), { mode: 'cells', why: 'unknown', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { ZELLIJ: '0', TERM_PROGRAM: 'ghostty' } })).marker(), { mode: 'cells', why: 'multiplexer', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { STY: '1.tty.host', KITTY_WINDOW_ID: '1' } })).marker(), { mode: 'cells', why: 'multiplexer', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { TERM: 'xterm-kitty' } })).marker(), { mode: 'image', why: 'terminal', wasm: 'ok' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'tmux', TMUX: '/tmp/tmux-1/default,1,0', ITERM_SESSION_ID: 'w0t0p0' } })).marker(), { mode: 'cells', why: 'multiplexer', wasm: 'ok' }, 'ITERM_SESSION_ID is not read');
});

test('a wasm that will not compile: one log line, cells, the pane keeps going', async () => {
  const { $, marker } = await boot({ env: { TERM_PROGRAM: 'ghostty' }, wasm: 'fail' });
  assert.equal($.wasm.compiles.length, 1);
  assert.equal($.ui.logs.filter((l) => l.includes('charts.wasm')).length, 1);
  assert.deepEqual(marker(), { mode: 'cells', why: 'wasm', wasm: 'failed' });
  assert.deepEqual(
    $.ui.logs.filter((l) => l.includes('failed')),
    [],
    'nothing else failed: no session.start failure, no init failure',
  );
});

test('the probe blit: a deny switches the session to cells and the marker keeps tmux\'s fix', async () => {
  const { $, marker } = await boot({ env: { KITTY_WINDOW_ID: '1', TMUX: '/tmp/tmux-1/default,1,0' } });
  assert.deepEqual(marker(), { mode: 'image', why: 'terminal', wasm: 'ok' });
  Object.assign($.ui.blitAnswer, { deny: 'the Image draws its alt', fix: 'tmux-passthrough' });
  await probeCharts($, 'cctop', 'ctx', 'iVBORw0KGgo=');
  await settle();
  assert.equal($.ui.blits.length, 1);
  assert.deepEqual($.ui.blits[0], { requestId: 'cctop', key: 'ctx', source: { png: 'iVBORw0KGgo=' } });
  assert.deepEqual(marker(), { mode: 'cells', why: 'probe', wasm: 'ok', fix: 'tmux-passthrough' });
  await probeCharts($, 'cctop', 'ctx', 'iVBORw0KGgo=');
  assert.equal($.ui.blits.length, 1, 'probed once');
});

test('the probe blit: a taken source keeps pictures', async () => {
  const { $, marker } = await boot({ env: { KITTY_WINDOW_ID: '1', TMUX: '/tmp/tmux-1/default,1,0' } });
  await probeCharts($, 'cctop', 'ctx', 'iVBORw0KGgo=');
  assert.deepEqual(marker(), { mode: 'image', why: 'terminal', wasm: 'ok' });
});
