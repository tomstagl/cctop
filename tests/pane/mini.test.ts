import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { CommandRunResult, ProcessRunResult } from 'claude-code';
import { fakeEngine, fakeOn, type FakeEngine, type ProcessScript } from './harness';
import { QUERY_FIXTURES, fixture } from './fixture';
import { register } from '../../plugin/hooks/pane';
import { initialModel, surfacesOn, type Model } from '../../plugin/hooks/model';

// `/cctop-pane mini`: cctop keeps running (poller, timers, marker) with the
// Pane closed, so the prompt surfaces can show POC 4's screen.
const T0 = Date.UTC(2026, 10, 30, 12, 0, 0);
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const MANIFEST = '/plugins/cctop/.claude-plugin/plugin.json';
const manifest = readFileSync(join(__dirname, '..', '..', '..', 'plugin', '.claude-plugin', 'plugin.json'), 'utf8');
const SURFACE = { columns: 160, bodyColumns: 72 };
const HELP = `Commands:\n${['summary', 'coach', 'tools', 'files', 'agents', 'advice', 'events'].map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const MINI = 'cctop mini: the pane is off screen, its nudge, gauges and alerts sit around the prompt. /cctop-pane brings the pane back, /cctop-pane close turns cctop off.';

function boot(opts: { store?: Record<string, unknown> } = {}) {
  const process: Record<string, ProcessScript> = { 'cctop --version': ok('cctop 0.10.0\n'), 'cctop query --help': ok(HELP) };
  for (const verb of QUERY_FIXTURES) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, process, store: opts.store, files: { [MANIFEST]: manifest } });
  const { on, dispatch } = fakeOn($, { surface: SURFACE });
  register(on, {});
  const start = async () => {
    await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
    await settle();
    await settle();
  };
  const run = async (args: string) => {
    const r = await dispatch<CommandRunResult>('command.run', { command: 'cctop-pane', args, origin: { kind: 'composer' } });
    await settle();
    await settle();
    return r;
  };
  const queries = () => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] !== '--help').length;
  const marker = () => JSON.parse($.fs.files.get(MARKER) ?? 'null') as Record<string, unknown> | null;
  const tick = async () => {
    $.clock.tick(15_000);
    await settle();
    await settle();
  };
  return { $, dispatch, start, run, queries, marker, tick };
}

const stored = ($: FakeEngine): unknown => $.store.map.get('pane');

test('mini from off starts cctop without a Pane', async () => {
  const { $, start, run, queries, marker, tick } = await boot();
  await start();
  const r = await run('mini');
  assert.equal(r.text, MINI);
  assert.deepEqual([...$.ui.openIds], [], 'no Pane is opened');
  const before = queries();
  await tick();
  assert.ok(queries() > before, 'the poller runs in mini');
  assert.deepEqual(stored($), { open: false, view: 'overview', mini: true });
  assert.equal(marker()?.mini, true);
  assert.equal(marker()?.open, false);
});

test('mini from an open Pane closes the Pane and keeps polling', async () => {
  const { $, start, run, queries, tick } = await boot();
  await start();
  await run('');
  assert.deepEqual([...$.ui.openIds], ['cctop']);
  const r = await run('mini');
  assert.equal(r.text, MINI);
  assert.deepEqual([...$.ui.openIds], []);
  const before = queries();
  await tick();
  assert.ok(queries() > before, 'the poller keeps running');
});

test('mini twice answers it already is', async () => {
  const { start, run } = await boot();
  await start();
  await run('mini');
  assert.equal((await run('mini')).text, 'cctop is already mini.');
});

test('the pane comes back from mini', async () => {
  const { $, start, run } = await boot();
  await start();
  await run('mini');
  await run('');
  assert.deepEqual([...$.ui.openIds], ['cctop']);
  assert.deepEqual(stored($), { open: true, view: 'overview' });
  await run('mini');
  await run('tools');
  assert.deepEqual([...$.ui.openIds], ['cctop']);
  assert.deepEqual(stored($), { open: true, view: 'tools' });
});

test('close from mini turns cctop off', async () => {
  const { $, start, run, queries, tick } = await boot();
  await start();
  await run('mini');
  assert.equal((await run('close')).text, 'cctop pane closed');
  const before = queries();
  await tick();
  assert.equal(queries(), before, 'no queries once off');
  assert.equal($.clock.pending(), 0);
  assert.deepEqual(stored($), { open: false, view: 'overview' });
});

test('ctrl+x x on the docked Pane turns cctop off, not into mini', async () => {
  const { $, dispatch, start, run, queries, tick } = await boot();
  await start();
  await run('');
  await dispatch('ui.close', { id: 'cctop', origin: { kind: 'person' } });
  await settle();
  const before = queries();
  await tick();
  assert.equal(queries(), before);
  assert.deepEqual(stored($), { open: false, view: 'overview' });
});

test('a reload in mini restores mini', async () => {
  const { $, start, queries, tick } = await boot({ store: { pane: { open: false, view: 'coach', mini: true } } });
  await start();
  assert.deepEqual($.ui.opens, [], 'no Pane is opened');
  const before = queries();
  await tick();
  assert.ok(queries() > before, 'the poller runs after the restore');
  assert.deepEqual(stored($), { open: false, view: 'coach', mini: true });
});

test('surfacesOn: only in mini or with the open Pane not drawn', () => {
  const m = (over: Partial<Model>): Model => ({ ...initialModel(), ...over });
  assert.equal(surfacesOn(m({})), false, 'off');
  assert.equal(surfacesOn(m({ open: true, visibility: 'visible' })), false, 'drawn');
  assert.equal(surfacesOn(m({ open: true, visibility: 'unknown' })), false, 'not yet known');
  assert.equal(surfacesOn(m({ open: true, visibility: 'hidden' })), true, 'behind /diff');
  assert.equal(surfacesOn(m({ mini: true })), true, 'mini');
});

test('the command\'s hint names mini', async () => {
  const { $, start } = await boot();
  await start();
  assert.equal($.command.registered[0]?.argumentHint, '[view|mini|close]');
});
