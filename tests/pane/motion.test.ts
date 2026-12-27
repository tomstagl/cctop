import { test } from 'node:test';
import assert from 'node:assert/strict';
import { sliceKey, toBase64, type Span } from '../../plugin/hooks/charts';
import { BLITS_PER_STEP, MEASURED, burstSteps, mayMove, motionChoice, type Move, type MotionEnv } from '../../plugin/hooks/motion';

// When a chart may ease to its new values (#80): one test a switch, and the
// steps of one burst.

const cells = (env: MotionEnv) => motionChoice(env, 'cells');
const off = (why: string) => ({ on: false, why });
const on = (why: string) => ({ on: true, why });
const tmux = (version?: string): MotionEnv => ({ tmux: true, termProgram: 'tmux', ...(version === undefined ? {} : { termVersion: version }) });

test('off by default everywhere: no terminal was measured yet', () => {
  assert.deepEqual([...MEASURED], []);
  assert.deepEqual(cells({}), off('unmeasured'));
  for (const termProgram of ['ghostty', 'Apple_Terminal', 'WezTerm', 'vscode', 'kitty']) assert.deepEqual(cells({ termProgram }), off('unmeasured'), termProgram);
});

test('[pane] motion turns it on and off', () => {
  assert.deepEqual(cells({ termProgram: 'WezTerm', config: 'on' }), on('config'));
  assert.deepEqual(cells({ termProgram: 'WezTerm', config: 'off' }), off('config'));
  for (const config of ['auto', 'yes', '']) assert.deepEqual(cells({ termProgram: 'WezTerm', config }), off('unmeasured'), config);
});

test('off on iTerm2, also inside tmux and with the setting on', () => {
  assert.deepEqual(cells({ termProgram: 'iTerm.app', config: 'on' }), off('iterm2'));
  assert.deepEqual(cells({ ...tmux('3.7'), lcTerminal: 'iTerm2', config: 'on' }), off('iterm2'));
});

test('off in tmux before 3.7', () => {
  for (const v of ['3.6a', '3.5', 'next-3.6', 'next-3.7', '2.9', 'openbsd', undefined]) assert.deepEqual(cells({ ...tmux(v), config: 'on' }), off('tmux'), v);
  for (const v of ['3.7', '3.7b', 'next-3.8', '3.10', '4.0']) assert.deepEqual(cells({ ...tmux(v), config: 'on' }), on('config'), v);
  // TERM_PROGRAM names another terminal: its version says nothing of tmux.
  assert.deepEqual(cells({ tmux: true, termProgram: 'WezTerm', termVersion: '2024.1', config: 'on' }), off('tmux'));
});

test('off in zellij and screen', () => {
  assert.deepEqual(cells({ zellij: true, config: 'on' }), off('multiplexer'));
  assert.deepEqual(cells({ screen: true, config: 'on' }), off('multiplexer'));
});

test('CCTOP_PANE_MOTION beats the terminal and the setting', () => {
  assert.deepEqual(cells({ override: 'on', termProgram: 'iTerm.app' }), on('override'));
  assert.deepEqual(cells({ override: 'on', ...tmux('3.6a') }), on('override'));
  assert.deepEqual(cells({ override: 'off', config: 'on' }), off('override'));
  assert.deepEqual(cells({ override: 'auto', config: 'on' }), on('config'));
});

test('NO_COLOR turns it off, whatever else is set', () => {
  assert.deepEqual(cells({ noColor: true, termProgram: 'WezTerm', config: 'on' }), off('no-color'));
  assert.deepEqual(cells({ noColor: true, override: 'on' }), off('no-color'));
});

test('never with pictures', () => {
  assert.deepEqual(motionChoice({ override: 'on' }, 'image'), off('pictures'));
});

test('off with reduced motion, off without focus', () => {
  assert.equal(mayMove(true, 'focused'), false);
  assert.equal(mayMove(false, 'blurred'), false);
  assert.equal(mayMove(undefined, 'unknown'), true);
  assert.equal(mayMove(false, undefined), true);
});

/** One row of `n` turns of two cells, turn `x` holding the byte `v(x)`. */
const row = (n: number, v: (x: number) => number): string => toBase64(Uint8Array.from({ length: n * 24 }, (_, i) => v(Math.floor(i / 24))));
const spans = (n: number): Span[] => Array.from({ length: n }, (_, x) => ({ x, x0: x * 2, x1: x * 2 + 2 }));
/** `n` turns of which the last `moving` go from 0 to 4 in four frames. */
const move = (n: number, moving: number, more: Partial<Move> = {}): Move => {
  const at = (k: number) => row(n, (x) => (x >= n - moving ? k : 9));
  return { key: 'page-cost', cols: n * 2, rows: 1, spans: spans(n), from: at(0), frames: [at(1), at(2), at(3), at(4)], ...more };
};

test('a step blits only the turns that changed', () => {
  const steps = burstSteps([move(30, 1)])!;
  assert.equal(steps.length, 4);
  steps.forEach((step, i) => assert.deepEqual(step, [{ key: sliceKey('page-cost', 29), cells: row(1, () => i + 1), columns: 2, rows: 1 }]));
  // Two charts move together; one without turns goes out whole.
  const both = burstSteps([move(30, 1), move(3, 1, { key: 'coach-cost', spans: undefined })])!;
  assert.deepEqual(both[0]!.map((b) => [b.key, b.columns]), [[sliceKey('page-cost', 29), 2], ['coach-cost', 6]]);
});

test('a burst that needs too many blits is none', () => {
  assert.equal(BLITS_PER_STEP, 6);
  assert.equal(burstSteps([move(30, 7)]), null);
  assert.equal(burstSteps([move(30, 6)])!.length, 4);
  assert.equal(burstSteps([move(30, 4), move(30, 3, { key: 'page-context' })]), null, 'over all charts');
});

test('frames that equal the cells before are none', () => {
  const m = move(5, 0);
  assert.equal(burstSteps([m]), null);
  assert.equal(burstSteps([]), null);
  assert.equal(burstSteps([{ ...m, frames: [] }]), null);
});
