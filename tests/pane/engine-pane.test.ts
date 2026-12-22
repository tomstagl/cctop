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
import { QUERY_FIXTURES, fixture } from './fixture';
import { register } from '../../plugin/hooks/pane';
import { LEASE_TEXT, pollText, serveArgv } from '../../plugin/hooks/engine';

const SURFACE = { columns: 160, bodyColumns: 72 };
const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const MANIFEST = '/plugins/cctop/.claude-plugin/plugin.json';
const manifest = readFileSync(join(__dirname, '..', '..', '..', 'plugin', '.claude-plugin', 'plugin.json'), 'utf8');

const VERBS = ['summary', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const HELP = `Commands:\n${VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

function binaryScripts(): Record<string, ProcessScript> {
  const scripts: Record<string, ProcessScript> = { 'cctop --version': ok('cctop 0.12.0\n'), 'cctop query --help': ok(HELP) };
  for (const verb of QUERY_FIXTURES) scripts[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  scripts[`cctop query coach --snooze A23 --session ${SESSION} --surface pane`] = ok(JSON.stringify({ ...fixture<Record<string, unknown>>('coach'), next: null, snooze: 'A23 snoozed for 5 turns' }));
  return scripts;
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

// The engine's hello and a first round from the fixtures, of the verbs the pane asks.
function serve(child: FakeChild): void {
  child.out(`${JSON.stringify({ kind: 'hello', schema: 1, version: '0.12.0', verbs: VERBS })}\n`);
  const answers = Object.fromEntries(VERBS.map((v) => [v, fixture(v as (typeof QUERY_FIXTURES)[number])]));
  child.out(`${JSON.stringify({ kind: 'round', seq: 1, ms: 30, answers, errors: {}, answered: VERBS })}\n`);
}

type Boot = {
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
      process: binaryScripts(),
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

test('a snooze asks the engine for the coach afresh', async () => {
  const b = boot();
  await openPane(b);
  const child = b.opened()[0] as FakeChild;
  serve(child);
  await settle();
  await b.command('coach');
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
