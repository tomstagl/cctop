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
  cellPx,
  chartsMarker,
  DEFAULT_CELL,
  decideCharts,
  drawPicture,
  fromBase64,
  instantiateCharts,
  nativePicture,
  needsProbe,
  paletteOf,
  pictureKey,
  probeOf,
  startCharts,
  toBase64,
  type ChartsEnv,
  type ChartsMode,
  type ChartRenderer,
  type ChartsWhy,
  type Drawn,
  type PictureJob,
  type Probe,
} from '../../plugin/hooks/charts';
import { fixture } from './fixture';

// US-006: the decision (a pure table), the wasm wrapper on the real
// charts.wasm, and the pane's wiring: one compile, the marker's `charts`,
// the failure path that draws the query's cells.

const root = join(__dirname, '..', '..', '..');

type Row = [string, ChartsEnv, Probe, ChartsMode, ChartsWhy];

test('the allowlist: pictures only in kitty and Ghostty, cells everywhere else', () => {
  const table: Row[] = [
    // Known picture terminals, by their own variable or by TERM (which ssh forwards).
    ['kitty', { kitty: true, term: 'xterm-kitty' }, 'unknown', 'image', 'terminal'],
    ['kitty over SSH', { term: 'xterm-kitty' }, 'unknown', 'image', 'terminal'],
    ['Ghostty', { termProgram: 'ghostty', term: 'xterm-ghostty' }, 'unknown', 'image', 'terminal'],
    ['Ghostty over SSH', { term: 'xterm-ghostty' }, 'unknown', 'image', 'terminal'],
    // tmux: only kitty outside, and the probe has the last word.
    ['kitty inside tmux', { kitty: true, tmux: true, termProgram: 'tmux', term: 'tmux-256color' }, 'unknown', 'image', 'terminal'],
    ['kitty inside tmux, probe drew it', { kitty: true, tmux: true, termProgram: 'tmux', term: 'tmux-256color' }, 'ok', 'image', 'terminal'],
    ['kitty inside tmux, probe drew the alt', { kitty: true, tmux: true, termProgram: 'tmux', term: 'tmux-256color' }, 'denied', 'cells', 'probe'],
    // iTerm2 draws cells (#78), pictures when asked.
    ['local iTerm2', { termProgram: 'iTerm.app', term: 'xterm-256color' }, 'unknown', 'cells', 'terminal'],
    ['iTerm2, pictures asked for', { override: 'image', termProgram: 'iTerm.app' }, 'unknown', 'image', 'override'],
    ['iTerm2, pictures in the config', { config: 'image', termProgram: 'iTerm.app' }, 'unknown', 'image', 'config'],
    ['iTerm2 started from kitty', { kitty: true, termProgram: 'iTerm.app', term: 'xterm-256color' }, 'unknown', 'cells', 'terminal'],
    ['iTerm2 over SSH', { term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['iTerm2 inside tmux', { termProgram: 'tmux', tmux: true, term: 'tmux-256color' }, 'unknown', 'cells', 'multiplexer'],
    // Everything else: cells, nothing tried.
    ['WezTerm', { termProgram: 'WezTerm', term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Alacritty', { term: 'alacritty' }, 'unknown', 'cells', 'unknown'],
    ['Warp', { termProgram: 'WarpTerminal', term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Zed', { termProgram: 'zed', term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['JetBrains', { term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Windows Terminal', { term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Terminal.app', { termProgram: 'Apple_Terminal', term: 'xterm-256color' }, 'unknown', 'cells', 'terminal'],
    ['VS Code', { termProgram: 'vscode', term: 'xterm-256color' }, 'unknown', 'cells', 'terminal'],
    // TERM is set by the terminal that runs, for its own children (VS Code,
    // Terminal.app, WezTerm, Zed and Warp set theirs), so it names that
    // terminal; KITTY_WINDOW_ID and TERM_PROGRAM are inherited from a parent
    // shell unless the terminal sets its own, so the kitty variable counts
    // only where no TERM_PROGRAM says otherwise.
    ['VS Code started from kitty', { kitty: true, termProgram: 'vscode', term: 'xterm-256color' }, 'unknown', 'cells', 'terminal'],
    ['Terminal.app started from kitty', { kitty: true, termProgram: 'Apple_Terminal', term: 'xterm-256color' }, 'unknown', 'cells', 'terminal'],
    ['WezTerm started from kitty', { kitty: true, termProgram: 'WezTerm', term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Zed started from kitty', { kitty: true, termProgram: 'zed', term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Warp started from kitty', { kitty: true, termProgram: 'WarpTerminal', term: 'xterm-256color' }, 'unknown', 'cells', 'unknown'],
    ['Alacritty started from kitty', { kitty: true, term: 'alacritty' }, 'unknown', 'cells', 'unknown'],
    ['foot started from kitty', { kitty: true, term: 'foot' }, 'unknown', 'cells', 'unknown'],
    ['WezTerm with its own TERM, started from kitty', { kitty: true, term: 'wezterm' }, 'unknown', 'cells', 'unknown'],
    ['kitty started from a Terminal.app shell', { kitty: true, termProgram: 'Apple_Terminal', term: 'xterm-kitty' }, 'unknown', 'image', 'terminal'],
    ['kitty started from a WezTerm shell', { kitty: true, termProgram: 'WezTerm', term: 'xterm-kitty' }, 'unknown', 'image', 'terminal'],
    ['kitty with TERM set to xterm-256color', { kitty: true, term: 'xterm-256color' }, 'unknown', 'image', 'terminal'],
    ['Ghostty inside tmux', { termProgram: 'tmux', tmux: true, term: 'tmux-256color' }, 'unknown', 'cells', 'multiplexer'],
    ['Ghostty inside a tmux that kept TERM_PROGRAM', { termProgram: 'ghostty', tmux: true }, 'unknown', 'cells', 'multiplexer'],
    ['zellij in Ghostty', { zellij: true, termProgram: 'ghostty', term: 'xterm-ghostty' }, 'unknown', 'cells', 'multiplexer'],
    ['zellij in kitty', { zellij: true, kitty: true }, 'unknown', 'cells', 'multiplexer'],
    ['screen in kitty', { screen: true, kitty: true, term: 'screen' }, 'unknown', 'cells', 'multiplexer'],
    ['unknown', {}, 'unknown', 'cells', 'unknown'],
    ['an unknown terminal stays cells whatever a probe said', {}, 'ok', 'cells', 'unknown'],
    // The override and the config beat every step.
    ['override image in screen', { override: 'image', screen: true, kitty: true }, 'unknown', 'image', 'override'],
    ['override image in tmux', { override: 'image', tmux: true, termProgram: 'tmux' }, 'unknown', 'image', 'override'],
    ['override image beats a denied probe', { override: 'image', tmux: true, kitty: true }, 'denied', 'image', 'override'],
    ['override cells in kitty', { override: 'cells', kitty: true }, 'unknown', 'cells', 'override'],
    ['config image in WezTerm', { config: 'image', termProgram: 'WezTerm' }, 'unknown', 'image', 'config'],
    ['override auto falls to config cells', { override: 'auto', config: 'cells', termProgram: 'ghostty' }, 'unknown', 'cells', 'config'],
    ['config typo pictures in Ghostty', { config: 'pictures', termProgram: 'ghostty' }, 'unknown', 'image', 'terminal'],
  ];
  for (const [name, env, probe, mode, why] of table) {
    assert.deepEqual(chartsChoice(env, probe), { mode, why }, name);
    assert.equal(decideCharts(env, probe), mode, name);
  }
});

test('needsProbe: only pictures inside tmux, until the answer is known', () => {
  const kittyTmux: ChartsEnv = { kitty: true, tmux: true, termProgram: 'tmux' };
  assert.equal(needsProbe({ env: kittyTmux, probe: 'unknown', wasm: 'ok' }), true);
  assert.equal(needsProbe({ env: { override: 'image', tmux: true }, probe: 'unknown', wasm: 'ok' }), true, 'a forced image in tmux probes too');
  assert.equal(needsProbe({ env: { termProgram: 'ghostty' }, probe: 'unknown', wasm: 'ok' }), false, 'Ghostty outside tmux is known');
  assert.equal(needsProbe({ env: { override: 'image' }, probe: 'unknown', wasm: 'ok' }), false, 'a forced image outside tmux');
  assert.equal(needsProbe({ env: { termProgram: 'iTerm.app' }, probe: 'unknown', wasm: 'ok' }), false, 'iTerm2');
  assert.equal(needsProbe({ env: { override: 'image', termProgram: 'iTerm.app' }, probe: 'unknown', wasm: 'ok' }), false, 'pictures asked for in iTerm2');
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

// Today's loops, kept as the reference the built-ins must match.
function refBase64(bytes: Uint8Array): string {
  const abc = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const n = ((bytes[i] ?? 0) << 16) | ((bytes[i + 1] ?? 0) << 8) | (bytes[i + 2] ?? 0);
    out += abc.charAt((n >> 18) & 63) + abc.charAt((n >> 12) & 63);
    out += i + 1 < bytes.length ? abc.charAt((n >> 6) & 63) : '=';
    out += i + 2 < bytes.length ? abc.charAt(n & 63) : '=';
  }
  return out;
}
const refLatin1 = (bytes: Uint8Array): string => {
  let text = '';
  for (const b of bytes) text += String.fromCharCode(b);
  return text;
};
/** Seeded bytes: a buffer per length 0…300 and one of 1 MiB. */
function seeded(): Uint8Array[] {
  let x = 0x2545f491;
  const next = () => {
    x ^= x << 13;
    x ^= x >>> 17;
    x ^= x << 5;
    return x & 255;
  };
  const out = Array.from({ length: 301 }, (_, n) => Uint8Array.from({ length: n }, next));
  out.push(Uint8Array.from({ length: 1 << 20 }, next));
  return out;
}
const G = globalThis as unknown as { btoa?: unknown; atob?: unknown; TextDecoder?: unknown };
const U8 = Uint8Array as unknown as { fromBase64?: (text: string) => Uint8Array };
function without<T>(name: 'btoa' | 'atob', run: () => T): T {
  const kept = G[name];
  delete G[name];
  try {
    return run();
  } finally {
    G[name] = kept;
  }
}

test('toBase64 takes the built-in when the runtime has one', () => {
  let calls = 0;
  const bytes = Uint8Array.from([1, 2, 3]) as Uint8Array & { toBase64?: () => string };
  bytes.toBase64 = () => {
    calls += 1;
    return 'X';
  };
  assert.equal(toBase64(bytes), 'X');
  assert.equal(calls, 1);
});

test('toBase64 without the built-in equals the old loop', () => {
  const buffers = seeded();
  assert.equal(typeof G.btoa, 'function', 'Node has btoa: the btoa path');
  for (const b of buffers) assert.equal(toBase64(b), refBase64(b), `btoa, ${b.length} bytes`);
  without('btoa', () => {
    for (const b of buffers) assert.equal(toBase64(b), refBase64(b), `loop, ${b.length} bytes`);
  });
});

test('fromBase64 takes Uint8Array.fromBase64 when present, else atob, and answers null for bad input on every path', () => {
  const buffers = seeded().slice(0, 301);
  const bad = ['a', '@@@@', 'ab=c'];
  let calls = 0;
  U8.fromBase64 = (text: string) => {
    calls += 1;
    if (!/^[A-Za-z0-9+/]*={0,2}$/.test(text) || text.replace(/=+$/, '').length % 4 === 1) throw new SyntaxError('not base64');
    return new Uint8Array(Buffer.from(text, 'base64'));
  };
  try {
    assert.deepEqual([...(fromBase64('AQID') ?? [])], [1, 2, 3]);
    assert.equal(calls, 1, 'the built-in was used');
    for (const t of bad) assert.equal(fromBase64(t), null, `built-in: ${t}`);
  } finally {
    delete U8.fromBase64;
  }
  for (const b of buffers) assert.deepEqual([...(fromBase64(refBase64(b)) ?? [0])], [...b], `atob, ${b.length} bytes`);
  for (const t of bad) assert.equal(fromBase64(t), null, `atob: ${t}`);
  without('atob', () => {
    for (const b of buffers) assert.deepEqual([...(fromBase64(refBase64(b)) ?? [0])], [...b], `loop, ${b.length} bytes`);
    for (const t of bad) assert.equal(fromBase64(t), null, `loop: ${t}`);
  });
});

test('cells() gives the same text as before, through TextDecoder', async () => {
  const module = await realModule();
  const renderer = await instantiateCharts(module);
  const ex = (await WebAssembly.instantiate(module, {})).exports as unknown as {
    memory: { buffer: ArrayBuffer };
    alloc(n: number): number;
    free(p: number, n: number): void;
    render(kind: number, p: number, n: number, cols: number, rows: number, scale: number, mode: number): number;
  };
  const kinds = ['area_forecast', 'cumulative_forecast', 'bars', 'pills', 'heat', 'stacked_bar', 'progress', 'turn_area', 'hill'];
  const charts = fixture<{ charts: { id: string; spec: { kind: string } }[] }>('overview-b').charts;
  assert.ok(charts.length > 0);
  for (const c of charts) {
    const json = new TextEncoder().encode(JSON.stringify(c.spec));
    const sp = ex.alloc(json.length);
    new Uint8Array(ex.memory.buffer, sp, json.length).set(json);
    const out = ex.render(kinds.indexOf(c.spec.kind), sp, json.length, 46, 8, 1, 1);
    ex.free(sp, json.length);
    const len = new DataView(ex.memory.buffer).getUint32(out, true);
    const raw = new Uint8Array(ex.memory.buffer, out + 4, len).slice();
    ex.free(out, 4 + len);
    assert.equal(renderer.cells(c.spec, 46, 8), refLatin1(raw), c.id);
  }
});

test('cellPx keeps 32 px a row and takes the width from the cell\'s proportion', () => {
  assert.deepEqual(cellPx(undefined), { w: 16, h: 32 });
  assert.deepEqual(cellPx({ width: 8, height: 17 }), { w: 15, h: 32 });
  assert.deepEqual(cellPx({ width: 16, height: 34 }), { w: 15, h: 32 }, 'points or device pixels: the same proportion');
  assert.deepEqual(cellPx({ width: 7, height: 16 }), { w: 14, h: 32 });
  assert.deepEqual(cellPx({ width: 10, height: 10 }), { w: 16, h: 32 }, 'clamped: never wider than today');
  assert.deepEqual(cellPx({ width: 4, height: 20 }), { w: 12, h: 32 }, 'clamped');
  assert.deepEqual(cellPx({ width: 0, height: 0 }), DEFAULT_CELL);
  assert.deepEqual(cellPx({ width: Number.NaN, height: 17 }), DEFAULT_CELL);
  assert.deepEqual(cellPx({ width: 8, height: Number.POSITIVE_INFINITY }), DEFAULT_CELL);
});

test('pictureKey is the text the picture is drawn from', () => {
  const job: PictureJob = { key: 'chart-spend', spec: { kind: 'bars', y: [1, 2] } as { kind: string }, cols: 40, rows: 8, cells: false };
  const k = pictureKey(job, 'image', DEFAULT_CELL);
  assert.equal(k, pictureKey({ ...job }, 'image', DEFAULT_CELL), 'the same job and cell: the same key');
  assert.equal(k, `${JSON.stringify(job.spec)}|40x8|image|dark|16x32`);
  assert.equal(pictureKey(job, 'image'), k, 'the cell defaults to 16 × 32');
  const others = [
    pictureKey({ ...job, spec: { kind: 'bars', y: [1, 3] } as { kind: string } }, 'image', DEFAULT_CELL),
    pictureKey({ ...job, cols: 41 }, 'image', DEFAULT_CELL),
    pictureKey({ ...job, rows: 9 }, 'image', DEFAULT_CELL),
    pictureKey(job, 'cells', DEFAULT_CELL),
    pictureKey(job, 'image', { w: 15, h: 32 }),
  ];
  for (const o of others) assert.notEqual(o, k, o);
  assert.match(pictureKey({ ...job, cells: true }, 'image', DEFAULT_CELL), /\|40x8\|cells/, 'a cells job reads cells');
  assert.match(pictureKey(job, 'cells', DEFAULT_CELL), /\|40x8\|cells/);
});

type PocFixture = { name: string; cols: number; rows: number; spec: { kind: string } };
const poc: PocFixture[] = JSON.parse(readFileSync(join(root, 'crates', 'cctop-charts', 'tests', 'fixtures', 'poc.json'), 'utf8'));

async function realModule(): Promise<WebAssembly.Module> {
  const $ = fakeEngine();
  return $.wasm.compile('./charts.wasm');
}

test('the wrapper draws every chart kind as a PNG and as Raster cells through the real wasm', async () => {
  const renderer = await instantiateCharts(await realModule());
  const ihdr = (png: string): [number, number] => {
    const b = Buffer.from(png, 'base64');
    const v = new DataView(b.buffer, b.byteOffset);
    return [v.getUint32(16), v.getUint32(20)];
  };
  for (const f of poc) {
    const png = renderer.png(f.spec, f.cols, f.rows, DEFAULT_CELL);
    assert.ok(png !== null, `${f.name}: png`);
    assert.deepEqual([...Buffer.from(png, 'base64').slice(0, 4)], [0x89, 0x50, 0x4e, 0x47], f.name);
    assert.deepEqual(ihdr(png), [f.cols * 16, f.rows * 32], `${f.name}: 16 × 32 px a cell`);
    const narrow = renderer.png(f.spec, f.cols, f.rows, { w: 14, h: 32 });
    assert.deepEqual(narrow === null ? null : ihdr(narrow), [f.cols * 14, f.rows * 32], `${f.name}: 14 × 32 px a cell`);
    const cells = renderer.cells(f.spec, f.cols, f.rows);
    assert.equal(cells?.length, f.cols * f.rows * 16, `${f.name}: cells`);
  }
  assert.equal(renderer.png({ kind: 'not-a-chart' }, 10, 2, DEFAULT_CELL), null, 'an unknown kind is refused, not thrown');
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
  assert.deepEqual(marker(), { mode: 'image', why: 'terminal', wasm: 'ok', palette: 'dark' });
});

test('the marker follows the order: CCTOP_PANE_CHARTS, config, terminal', async () => {
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'ghostty', CCTOP_PANE_CHARTS: 'cells' }, config: 'image' })).marker(), { mode: 'cells', why: 'override', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'ghostty' }, config: 'cells' })).marker(), { mode: 'cells', why: 'config', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'Apple_Terminal' } })).marker(), { mode: 'cells', why: 'terminal', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'iTerm.app' } })).marker(), { mode: 'cells', why: 'terminal', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'iTerm.app', CCTOP_PANE_CHARTS: 'image' } })).marker(), { mode: 'image', why: 'override', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { KITTY_WINDOW_ID: '3' } })).marker(), { mode: 'image', why: 'terminal', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({})).marker(), { mode: 'cells', why: 'unknown', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { ZELLIJ: '0', TERM_PROGRAM: 'ghostty' } })).marker(), { mode: 'cells', why: 'multiplexer', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { STY: '1.tty.host', KITTY_WINDOW_ID: '1' } })).marker(), { mode: 'cells', why: 'multiplexer', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { TERM: 'xterm-kitty' } })).marker(), { mode: 'image', why: 'terminal', wasm: 'ok', palette: 'dark' });
  assert.deepEqual((await boot({ env: { TERM_PROGRAM: 'tmux', TMUX: '/tmp/tmux-1/default,1,0', ITERM_SESSION_ID: 'w0t0p0' } })).marker(), { mode: 'cells', why: 'multiplexer', wasm: 'ok', palette: 'dark' }, 'ITERM_SESSION_ID is not read');
});

test('a wasm that will not compile: one log line, cells, the pane keeps going', async () => {
  const { $, marker } = await boot({ env: { TERM_PROGRAM: 'ghostty' }, wasm: 'fail' });
  assert.equal($.wasm.compiles.length, 1);
  assert.equal($.ui.logs.filter((l) => l.includes('charts.wasm')).length, 1);
  assert.deepEqual(marker(), { mode: 'cells', why: 'wasm', wasm: 'failed', palette: 'dark' });
  assert.deepEqual(
    $.ui.logs.filter((l) => l.includes('failed')),
    [],
    'nothing else failed: no session.start failure, no init failure',
  );
});

test('the probe blit: a deny switches the session to cells and the marker keeps tmux\'s fix', async () => {
  const { $, marker } = await boot({ env: { KITTY_WINDOW_ID: '1', TMUX: '/tmp/tmux-1/default,1,0' } });
  assert.deepEqual(marker(), { mode: 'image', why: 'terminal', wasm: 'ok', palette: 'dark' });
  Object.assign($.ui.blitAnswer, { deny: 'the Image draws its alt', fix: 'tmux-passthrough' });
  await probeCharts($, 'cctop', 'ctx', 'iVBORw0KGgo=');
  await settle();
  assert.equal($.ui.blits.length, 1);
  assert.deepEqual($.ui.blits[0], { requestId: 'cctop', key: 'ctx', source: { png: 'iVBORw0KGgo=' } });
  assert.deepEqual(marker(), { mode: 'cells', why: 'probe', wasm: 'ok', fix: 'tmux-passthrough', palette: 'dark' });
  await probeCharts($, 'cctop', 'ctx', 'iVBORw0KGgo=');
  assert.equal($.ui.blits.length, 1, 'probed once');
});

test('the probe blit: a taken source keeps pictures', async () => {
  const { $, marker } = await boot({ env: { KITTY_WINDOW_ID: '1', TMUX: '/tmp/tmux-1/default,1,0' } });
  await probeCharts($, 'cctop', 'ctx', 'iVBORw0KGgo=');
  assert.deepEqual(marker(), { mode: 'image', why: 'terminal', wasm: 'ok', palette: 'dark' });
});

// -- #77: a chart `cctop` drew at the pane's box --------------------------

/** A renderer that counts its calls and draws nothing real. */
function spyRenderer(): ChartRenderer & { calls: string[] } {
  const calls: string[] = [];
  return {
    calls,
    get renders() {
      return calls.length;
    },
    png: (_spec, cols, rows, cell, palette) => (calls.push(`png ${cols}x${rows} ${cell.w}x${cell.h} ${palette}`), 'WASMPNG'),
    cells: (_spec, cols, rows, palette) => (calls.push(`cells ${cols}x${rows} ${palette}`), 'WASMCELLS'),
    svg: (_spec, cols, rows, palette) => (calls.push(`svg ${cols}x${rows} ${palette}`), '<svg />'),
  };
}

const JOB: PictureJob = { key: 'chart-spend', spec: { kind: 'cumulative_forecast' }, cols: 46, rows: 8, cells: false };
const withNative = (n: Partial<Drawn>): PictureJob => ({ ...JOB, native: { key: JOB.key, cols: JOB.cols, rows: JOB.rows, palette: 'dark', ...n } });

test('drawPicture takes the native cells at its box and calls no wasm', () => {
  const r = spyRenderer();
  const p = drawPicture(r, withNative({ cells: 'NATIVE' }), 'cells');
  assert.deepEqual(p, { kind: 'raster', cells: 'NATIVE', cols: 46, rows: 8 });
  assert.equal(r.renders, 0);
});

test('native drawings for another box, mode or cell go to the wasm', () => {
  const cases: [string, PictureJob, ChartsMode][] = [
    ['one column off', { ...withNative({ cells: 'NATIVE' }), cols: 47 }, 'cells'],
    ['one row off', { ...withNative({ cells: 'NATIVE' }), rows: 7 }, 'cells'],
    ['a png asked as cells', withNative({ png: 'NATIVEPNG', cell: { w: 16, h: 32 } }), 'cells'],
    ['a png for 15 x 32 asked at 16 x 32', withNative({ png: 'NATIVEPNG', cell: { w: 15, h: 32 } }), 'image'],
    ['cells asked as a picture', withNative({ cells: 'NATIVE' }), 'image'],
  ];
  for (const [name, job, mode] of cases) {
    const r = spyRenderer();
    const p = drawPicture(r, job, mode, DEFAULT_CELL);
    assert.equal(r.renders, 1, name);
    assert.ok(p !== null && (p.kind === 'image' ? p.png === 'WASMPNG' : p.cells === 'WASMCELLS'), name);
  }
});

test('a native PNG at the cell asked for is the Image, no wasm', () => {
  const r = spyRenderer();
  const p = drawPicture(r, withNative({ png: 'NATIVEPNG', cell: { w: 16, h: 32 }, cells: 'NATIVE' }), 'image', { w: 16, h: 32 });
  assert.deepEqual(p, { kind: 'image', png: 'NATIVEPNG', cols: 46, rows: 8 });
  assert.equal(r.renders, 0);
  // A box an Image cannot take is cells, from the same drawing.
  const wide = { ...withNative({ cells: 'NATIVE' }), cells: true };
  assert.deepEqual(drawPicture(r, wide, 'image'), { kind: 'raster', cells: 'NATIVE', cols: 46, rows: 8 });
  assert.equal(r.renders, 0);
});

// -- #78: the charts' palette follows Claude Code's theme ------------------

test('paletteOf: any light theme is light; auto, which names no side, and the rest are dark', () => {
  const cases: [unknown, string][] = [
    ['dark', 'dark'],
    ['light', 'light'],
    ['light-daltonized', 'light'],
    ['dark-daltonized', 'dark'],
    ['light-ansi', 'light'],
    ['dark-ansi', 'dark'],
    ['auto', 'dark'],
    [undefined, 'dark'],
    [7, 'dark'],
    ['custom:x', 'dark'],
  ];
  for (const [theme, want] of cases) assert.equal(paletteOf(theme), want, String(theme));
});

test('a drawing in the other palette goes to the wasm, and a key names its palette', () => {
  const r = spyRenderer();
  const dark = withNative({ cells: 'NATIVE' });
  const light = withNative({ cells: 'NATIVE', palette: 'light' });
  assert.equal(nativePicture(dark, 'cells', DEFAULT_CELL, 'light'), null);
  assert.equal(nativePicture(light, 'cells', DEFAULT_CELL, 'dark'), null);
  assert.equal(nativePicture(light, 'cells', DEFAULT_CELL, 'light')?.kind, 'raster');
  assert.equal(drawPicture(r, dark, 'cells', DEFAULT_CELL, 'light')?.kind, 'raster');
  assert.deepEqual(r.calls, ['cells 46x8 light']);
  drawPicture(r, dark, 'image', DEFAULT_CELL, 'light');
  assert.equal(r.calls.at(-1), 'png 46x8 16x32 light');
  assert.notEqual(pictureKey(JOB, 'cells', DEFAULT_CELL, 'light'), pictureKey(JOB, 'cells', DEFAULT_CELL, 'dark'));
});

test('the wasm draws the light cells and pictures the Rust side pinned', async () => {
  const renderer = await instantiateCharts(await realModule());
  const f = poc[0]!;
  const [dark, light] = [renderer.cells(f.spec, f.cols, f.rows, 'dark'), renderer.cells(f.spec, f.cols, f.rows, 'light')];
  assert.ok(dark !== null && light !== null && dark !== light);
  assert.equal(renderer.cells(f.spec, f.cols, f.rows), dark, 'dark when nothing is said');
  assert.notEqual(renderer.png(f.spec, f.cols, f.rows, DEFAULT_CELL, 'light'), renderer.png(f.spec, f.cols, f.rows, DEFAULT_CELL, 'dark'));
});
