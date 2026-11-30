import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { besideRows, BESIDE_STEPS } from '../../plugin/hooks/views/beside';
import { lineWidth, type Line } from '../../plugin/hooks/views/frame';
import { QUERY_FIXTURES, fixture } from './fixture';
import { besideRender, fakeEngine, fakeOn } from './harness';
import { renderToText } from './render';
import { register } from '../../plugin/hooks/pane';

// POC 4's gauges beside the prompt: ctx, 5h, cache and spend in a cell of
// fixed width (24, 18 or 10), so it never jitters as the numbers move.
const clone = <T>(x: T): T => JSON.parse(JSON.stringify(x)) as T;
type Summary = { limits?: unknown; cache: { warm: { value: unknown } } };
// `limits` as `cctop query summary` writes it: `exhaustion_ms` an epoch-ms
// measured value (src/query.rs), the reset a bare epoch.
const NOW = Date.UTC(2026, 8, 12, 12, 0, 0);
const limits = (exhaustionIn: number | null) => ({
  five_hour: { value: 62, unit: '%', metric_id: 'limit_5h', approx: false },
  five_hour_resets_at_ms: NOW + 3 * 3_600_000,
  exhaustion_ms: exhaustionIn === null ? null : { value: NOW + exhaustionIn, unit: 'epoch_ms', metric_id: 'limit_exhaustion', approx: true },
});
const summary = (limits: unknown = { five_hour: { value: 62, unit: '%' }, exhaustion_ms: null }): Summary => {
  const s = clone(fixture<Summary>('summary'));
  s.limits = limits;
  return s;
};
const text = (l: Line): string => l.map((s) => s.text).join('');
const SPARKS = /[▁▂▃▄▅▆▇█]/;

test('the steps are 24, 18 and 10 columns', () => {
  assert.deepEqual([...BESIDE_STEPS], [24, 18, 10]);
});

test('each step draws three rows exactly its width', () => {
  const o = fixture('overview');
  for (const [max, want] of [[40, 24], [24, 24], [23, 18], [18, 18], [17, 10], [10, 10]] as const) {
    const rows = besideRows(summary(), o, max);
    assert.ok(rows !== null, `${max}`);
    assert.equal(rows.length, 3);
    for (const r of rows) assert.equal(lineWidth(r), want, `${max}: ${JSON.stringify(text(r))}`);
  }
});

test('the rows read ctx, 5h, then cache and spend', () => {
  const rows = besideRows(summary(), fixture('overview'), 24)!.map(text);
  assert.ok(rows[0]!.startsWith('ctx ') && rows[0]!.includes('40%'), rows[0]);
  assert.ok(rows[1]!.startsWith('5h ') && rows[1]!.includes('62%'), rows[1]);
  assert.ok(rows[2]!.startsWith('cache 50m') && rows[2]!.includes('$10.0'), rows[2]);
  assert.match(rows[2]!, SPARKS, 'the cost-per-turn sparkline at the widest step');
  const narrow = besideRows(summary(), fixture('overview'), 10)!.map(text);
  assert.deepEqual(narrow, ['ctx    40%', '5h     62%', 'cache 50m ']);
});

test('below the narrowest step nothing is drawn', () => {
  assert.equal(besideRows(summary(), undefined, 9), null);
  assert.equal(besideRows(summary(), undefined, 0), null);
});

test('the 5h flag shows when the window fills before reset', () => {
  const flagged = besideRows(summary(limits(6_600_000)), undefined, 24)!;
  assert.ok(text(flagged[1]!).trimEnd().endsWith('!'), text(flagged[1]!));
  assert.equal(text(besideRows(summary(limits(6_600_000)), undefined, 10)![1]!), '5h    62%!');
  for (const quiet of [summary(), summary(limits(null)), summary(limits(4 * 3_600_000))]) {
    assert.ok(!text(besideRows(quiet, undefined, 24)![1]!).includes('!'), 'no exhaustion, or only after the reset');
  }
});

test('a cold cache and missing values', () => {
  const cold = summary();
  cold.cache.warm.value = false;
  assert.ok(text(besideRows(cold, undefined, 24)![2]!).startsWith('cache cold'));
  const missing = besideRows(summary({ source: 'missing' }), undefined, 24)!;
  assert.ok(text(missing[1]!).includes('—'), text(missing[1]!));
  assert.equal(lineWidth(missing[1]!), 24);
});

test('no overview, no sparkline', () => {
  const r = besideRows(summary(), undefined, 24)![2]!;
  assert.doesNotMatch(text(r), SPARKS);
  assert.equal(lineWidth(r), 24);
});

const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

test('the gauges draw only when the surfaces are on', async () => {
  const SESSION = 'fake-session';
  const script: Record<string, ProcessRunResult> = { 'cctop --version': ok('cctop 0.10.0\n') };
  for (const verb of QUERY_FIXTURES) script[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  const $ = fakeEngine({ process: script, env: { HOME: '/home/user' } });
  const { on, dispatch } = fakeOn($, { surface: { columns: 160, bodyColumns: 72 } });
  register(on, {});
  await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
  await settle();
  const pane = async (args: string) => {
    await dispatch('command.run', { command: 'cctop-pane', args, origin: { kind: 'composer' } });
    await settle();
    await settle();
  };
  const cell = (max: number) => dispatch<RenderElement | string>('ui.render', besideRender(max), () => 'core');
  assert.equal(await cell(30), 'core', 'off');
  await pane('mini');
  const tree = await cell(30);
  assert.notEqual(tree, 'core');
  assert.ok(renderToText(tree as RenderElement, 30)[0]!.startsWith('ctx '));
  assert.equal(await cell(5), 'core', 'too narrow');
  await pane('coach');
  assert.equal(await cell(30), 'core', 'the Pane is drawn');
});
