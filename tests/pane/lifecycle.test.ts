import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { fakeEngine, fakeElements, fakeOn, paneRender, type FakeEngine, type ProcessScript } from './harness';
// The engine as the tests see it: fullscreen at 160 columns, the pane docked 72 wide.
const SURFACE = { columns: 160, bodyColumns: 72 };
import { renderToText } from './render';
import { QUERY_FIXTURES, fixture } from './fixture';
import { register, selfCheckLine } from '../../plugin/hooks/pane';
import { TESTED_WITH } from '../../plugin/hooks/model';

// US-008 through the headless harness with the manual clock: the redraw
// throttle, the timers' life with the pane, the store round-trip at
// session.start, the marker file and a render that throws.
const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const MANIFEST = '/plugins/cctop/.claude-plugin/plugin.json';
const manifest = readFileSync(join(__dirname, '..', '..', '..', 'plugin', '.claude-plugin', 'plugin.json'), 'utf8');
const PLUGIN_VERSION = (JSON.parse(manifest) as { version: string }).version;

const HELP = `Commands:\n${['summary', 'tools', 'files', 'agents', 'advice', 'events'].map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

function binaryScripts(): Record<string, ProcessScript> {
  const scripts: Record<string, ProcessScript> = { 'cctop --version': ok('cctop 0.9.0\n'), 'cctop query --help': ok(HELP) };
  for (const verb of QUERY_FIXTURES) scripts[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  return scripts;
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

type Origin = 'plugin' | 'person' | 'unload';

function boot(opts: { binary?: boolean; store?: Record<string, unknown>; isInteractive?: boolean } = {}) {
  const $ = fakeEngine({
    now: T0,
    env: { HOME: '/home/user' },
    process: opts.binary === false ? { 'cctop --version': new Error('ENOENT') } : binaryScripts(),
    store: opts.store,
    files: { [MANIFEST]: manifest },
  });
  const { on, dispatch, registrations } = fakeOn($, { surface: SURFACE });
  register(on, {});
  const start = () =>
    dispatch(
      'session.start',
      { cwd: '/home/user/project', surface: 'terminal', isInteractive: opts.isInteractive ?? true },
      () => ({ cwd: '/home/user/project' }),
    );
  const command = (args = '') => dispatch('command.run', { command: 'cctop-pane', args, origin: 'person' });
  const close = (kind: Origin, id = 'cctop') => dispatch('ui.close', { id, origin: { kind } });
  const turnStart = () => dispatch('turn.start', { text: 'hi', turnId: 't1' }, () => ({ turnId: 't1' }));
  const turnComplete = () =>
    dispatch('turn.complete', { answer: 'ok', durationMs: 2900, isAborted: false, turnId: 't1', reason: 'answer' }, () => ({
      text: 'ok',
    }));
  const compact = () => dispatch('session.compact', { trigger: 'auto', messages: [] }, () => ({}));
  const render = (columns = 80) => dispatch<RenderElement>('ui.render', paneRender('cctop', columns));
  const invalidates = () => $.ui.invalidates['ui.render'] ?? 0;
  const marker = () => JSON.parse($.fs.files.get(MARKER) ?? 'null') as Record<string, unknown> | null;
  const queries = () => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] !== '--help' && argv[2] !== 'config');
  return { $, dispatch, registrations, start, command, close, turnStart, turnComplete, compact, render, invalidates, marker, queries };
}

function stored($: FakeEngine): unknown {
  return $.store.map.get('pane');
}

test('20 model changes in 1 s produce at most 4 invalidates plus one trailing', async () => {
  const { $, start, command, compact, invalidates } = boot({ binary: false });
  await start();
  await settle();
  await command();
  await settle();
  // The open pane is idle and quiet: the first change after a gap draws at once.
  $.clock.tick(1000);
  const before = invalidates();
  await compact();
  assert.equal(invalidates(), before + 1, 'a lone change invalidates at once');

  $.clock.tick(1000);
  const base = invalidates();
  for (let i = 0; i < 20; i++) {
    if (i > 0) $.clock.tick(50);
    await compact();
  }
  const burst = invalidates() - base;
  assert.ok(burst <= 4, `${burst} invalidates inside one second`);
  assert.ok(burst >= 3, `${burst} invalidates: the throttle starves the pane`);
  // The surface draws on its frame, which also stands the hidden watch down.
  await settle();
  // Beside it waits the one deferred breakdown write the compactions inside
  // the spool's 15 s debounce left behind; it draws nothing.
  assert.equal($.clock.pending(), 3, 'one trailing call waits, the deferred spool write and the heartbeat');
  $.clock.tick(250);
  assert.equal(invalidates() - base, burst + 1, 'the trailing call lands once the gap has passed');
  await settle();
  assert.equal($.clock.pending(), 2, 'only the deferred spool write and the heartbeat are left');
  $.clock.tick(5000);
  assert.equal(invalidates() - base, burst + 1, 'nothing more without a change');
});

test('two changes in one tick, while the clock is being read, ask for one redraw', async () => {
  const { $, start, command, compact, invalidates } = boot({ binary: false });
  await start();
  await settle();
  await command();
  await settle();
  $.clock.tick(1000);
  const before = invalidates();
  // Neither dispatch is awaited before the other starts: both reach the
  // throttle before the clock (a Promise) has answered the first request.
  await Promise.all([compact(), compact()]);
  assert.equal(invalidates(), before + 1, 'the second change folds into the first request');
  await settle();
  // The timers left are the spool's (the second compaction landed inside
  // the breakdown debounce and left its deferred write) and the heartbeat.
  assert.equal($.clock.pending(), 2, 'no trailing redraw: nothing changed inside the gap');
});

test('no invalidate while the pane is closed', async () => {
  const { $, start, compact, turnStart, invalidates } = boot({ binary: false });
  await start();
  await settle();
  await turnStart();
  await compact();
  $.clock.tick(1000);
  assert.equal(invalidates(), 0);
});

for (const origin of ['plugin', 'person', 'unload'] as Origin[]) {
  test(`timers and the poller stop on ui.close from ${origin}, and only the books are kept after`, async () => {
    const { $, start, command, close, turnStart, turnComplete, queries, render } = boot();
    await start();
    await settle();
    await command();
    await settle();
    // A second of quiet lets the trailing redraw of the first tick land.
    $.clock.tick(1000);
    await turnStart();
    await settle();
    assert.equal($.clock.pending(), 3, 'the poller timer, the heartbeat and the clock step while open and busy: no usage timer (#73)');
    const polled = queries().length;
    assert.ok(polled > 0);
    const before = $.process.calls.length;

    await close(origin);
    await settle();
    assert.equal($.clock.pending(), 0, 'every timer is cancelled on close');
    assert.deepEqual(stored($), { open: false, view: 'overview' });

    // Closed: the turn hooks keep the books, but no timer, poll or usage read.
    await turnComplete();
    await turnStart();
    $.clock.tick(30000);
    await settle();
    assert.equal($.clock.pending(), 0);
    assert.equal($.process.calls.length, before, 'no query while closed');

    // Reopening shows the books were kept: the second turn is on the header.
    await command();
    await settle();
    const rows = renderToText(await render(80), 80);
    assert.ok(rows.some((r) => r.includes('turn 2')), JSON.stringify(rows));
    assert.ok(queries().length > polled, 'the poller runs again once reopened');
  });
}

test('a close of another pane is not ours', async () => {
  const { $, start, command, close, turnStart } = boot({ binary: false });
  await start();
  await settle();
  await command();
  await settle();
  $.clock.tick(1000);
  await turnStart();
  await settle();
  const pending = $.clock.pending();
  await close('person', 'other');
  await settle();
  assert.deepEqual(stored($), { open: true, view: 'overview' });
  assert.equal($.clock.pending(), pending, "our pane's timers keep running");
});

test('store round-trip: an interactive session.start reopens the pane on the saved view after the binary check', async () => {
  const { $, start, queries, render } = boot({ store: { pane: { open: true, view: 'files' } } });
  await start();
  assert.deepEqual($.ui.opens, [], 'the restore waits for the binary check');
  await settle();
  await settle();
  assert.deepEqual($.ui.opens, [{ id: 'cctop', title: 'cctop', backgroundColor: 'transparent' }]);
  assert.equal($.process.calls[0].join(' '), 'cctop --version');
  assert.ok(queries().length > 0, 'the poller starts with the restored pane');
  assert.deepEqual(stored($), { open: true, view: 'files' });
  const rows = renderToText(await render(80), 80);
  assert.match(rows[2], /^│ FILE\s+TOUCHES/, JSON.stringify(rows));
});

test('store round-trip: no reopen for a closed pane, a -p run or an empty store', async () => {
  for (const opts of [
    { store: { pane: { open: false, view: 'files' } } },
    { store: { pane: { open: true, view: 'files' } }, isInteractive: false },
    {},
  ]) {
    const { $, start } = boot(opts);
    await start();
    await settle();
    await settle();
    assert.deepEqual($.ui.opens, [], JSON.stringify(opts));
  }
  // A saved view the pane does not know falls back to the Overview.
  const { $, start } = boot({ store: { pane: { open: true, view: 'bogus' } } });
  await start();
  await settle();
  await settle();
  assert.deepEqual(stored($), { open: true, view: 'overview' });
});

// The marker as the module writes it: the session and load facts are fixed
// per boot, the rest changes with the pane.
function expectedMarker(rest: Record<string, unknown>): Record<string, unknown> {
  return {
    version: PLUGIN_VERSION,
    testedWith: TESTED_WITH,
    selfCheck: 'ok',
    sessionId: SESSION,
    loaded: true,
    loadedAt: new Date(T0).toISOString(),
    placement: 'dock',
    // What the fake engine's `$.agent.limits()` answers.
    facts: { agentLimits: { concurrent: 20, depth: 3, isBackgroundEnabled: true } },
    // HOME only in the fake environment: no terminal named, the wasm compiled.
    charts: { mode: 'cells', why: 'unknown', wasm: 'ok', palette: 'dark' },
    // No terminal was measured with moving charts, and nobody asked for them (#80).
    motion: { on: false, why: 'unmeasured' },
    // No `$.process.open` in the fake: the pane polls (#76).
    feed: { kind: 'poll', why: 'no process.open' },
    ...rest,
  };
}

test('marker: written at load, on open, refreshed by the tick, open:false on close, never removed', async () => {
  const { $, start, command, close, marker } = boot();
  await start();
  await settle();
  // Written as soon as the session id is known: `loaded` proves the module
  // runs in this session before any pane opens (cctop pane status reads it).
  assert.deepEqual(
    marker(),
    expectedMarker({
      openedAt: null,
      heartbeatAt: new Date(T0).toISOString(),
      open: false,
      visibility: 'unknown',
      bodyColumns: null,
      viewportColumns: null,
    }),
    'loaded, not open, before the pane opens',
  );

  await command();
  await settle();
  assert.deepEqual(
    marker(),
    expectedMarker({
      openedAt: new Date(T0).toISOString(),
      heartbeatAt: new Date(T0).toISOString(),
      open: true,
      visibility: 'visible',
      bodyColumns: 72,
      viewportColumns: 160,
    }),
  );

  $.clock.tick(10000);
  await settle();
  const ticked = marker();
  assert.equal(ticked?.heartbeatAt, new Date(T0 + 10000).toISOString(), JSON.stringify(ticked));
  assert.equal(ticked?.openedAt, new Date(T0).toISOString(), 'openedAt is the open, not the tick');
  assert.equal(ticked?.open, true);

  $.clock.tick(500);
  await close('person');
  await settle();
  assert.deepEqual(
    marker(),
    expectedMarker({
      openedAt: new Date(T0).toISOString(),
      heartbeatAt: new Date(T0 + 10500).toISOString(),
      open: false,
      visibility: 'unknown',
      bodyColumns: 72,
      viewportColumns: 160,
    }),
  );
  $.clock.tick(30000);
  await settle();
  assert.ok($.fs.files.has(MARKER), 'the file stays: $.fs cannot delete');
  assert.equal(marker()?.heartbeatAt, new Date(T0 + 10500).toISOString(), 'no heartbeat once closed');
});

test('marker: the command close writes open:false too', async () => {
  const { $, start, command, marker } = boot();
  await start();
  await settle();
  await command();
  await settle();
  $.clock.tick(300);
  await command('close');
  await settle();
  assert.equal(marker()?.open, false);
  assert.equal(marker()?.heartbeatAt, new Date(T0 + 300).toISOString());
  assert.equal($.clock.pending(), 0);
  assert.deepEqual(stored($), { open: false, view: 'overview' });
});

test('a throwing view renders the error line above the previous tree, and the hook has a .catch', async () => {
  const { $, registrations, start, command, render } = boot();
  await start();
  await settle();
  await command('tools');
  await settle();
  const good = await render(80);
  const goodRows = renderToText(good, 80);
  assert.match(goodRows[2], /^│ TOOL\s+N\s+ERR/, JSON.stringify(goodRows));

  // The view bar's Button throws from now on: the view cannot build.
  const table = fakeElements(new Map()) as unknown as Record<string, unknown>;
  $.ui.resolve = (() => ({
    ...table,
    Button: () => {
      throw new Error('boom');
    },
  })) as unknown as FakeEngine['ui']['resolve'];
  const bad = await render(80);
  const rows = renderToText(bad, 80);
  assert.equal(rows[0], 'cctop render error: boom');
  assert.deepEqual(rows.slice(1), goodRows, 'the last good tree follows the error line');
  const line = (bad as { children?: unknown[] }).children?.[0] as { type: string; props: Record<string, unknown> };
  assert.equal(line.type, 'Text');
  assert.equal(line.props.color, 'red');
  assert.ok($.ui.logs.some((l) => l.includes('render error: boom')), JSON.stringify($.ui.logs));

  const reg = registrations.find((r) => r.event === 'ui.render');
  assert.ok(reg?.catchHandler !== undefined, 'ui.render has a .catch');
});

// Issue #4, item 3: session.start checks the `$` surfaces the module cannot
// do without and says once what it found, before the marker; a surface that
// moved is one line naming the module and its contract, not a failure per
// hook, and the marker still says `loaded: true` with the cause.
test('self-check: one line at session.start names the plugin, the contract and ok; the marker carries both', async () => {
  const { $, start, marker } = boot();
  await start();
  await settle();
  const lines = $.ui.logs.filter((l) => l.startsWith('cctop: plugin '));
  assert.deepEqual(lines, [`cctop: plugin ${PLUGIN_VERSION} (hooks contract ${TESTED_WITH}) loaded; self-check ok`]);
  assert.equal(marker()?.version, PLUGIN_VERSION, 'the manifest is read before the marker: never version: null');
  assert.equal(marker()?.testedWith, TESTED_WITH);
  assert.equal(marker()?.selfCheck, 'ok');
  assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
});

test('self-check: a clock that no longer resolves a number is one line and a marker, and the hooks keep their books', async () => {
  const { $, start, command, turnStart, turnComplete, render, marker } = boot();
  // The next contract change, in the shape of issue #3: the host answers
  // something that is not a number.
  $.clock.now = (() => Promise.resolve({ ms: T0 })) as unknown as FakeEngine['clock']['now'];
  const before = Date.now();
  await start();
  await settle();
  const lines = $.ui.logs.filter((l) => l.startsWith('cctop: plugin '));
  assert.equal(lines.length, 1, JSON.stringify($.ui.logs));
  assert.equal(
    lines[0],
    selfCheckLine(PLUGIN_VERSION, { now: 0, problems: ['$.clock.now() resolved object, not a number'] }),
  );
  assert.match(lines[0], /self-check failed: \$\.clock\.now\(\) resolved object, not a number — /);
  assert.match(lines[0], /claude plugin update cctop@cctop/);
  const m = marker();
  assert.equal(m?.loaded, true, 'the marker is written with the cause');
  assert.equal(m?.selfCheck, '$.clock.now() resolved object, not a number');
  assert.equal(m?.version, PLUGIN_VERSION);
  const loadedAt = Date.parse(String(m?.loadedAt));
  assert.ok(loadedAt >= before && loadedAt <= Date.now(), `loadedAt falls back to Date.now(): ${String(m?.loadedAt)}`);

  // Every other hook reads the clock through the fallback: no failure line
  // beside the self-check's own.
  await command();
  await settle();
  await turnStart();
  await render(80);
  await turnComplete();
  await settle();
  const failures = $.ui.logs.filter((l) => l.includes('failed') && !l.startsWith('cctop: plugin '));
  assert.deepEqual(failures, [], JSON.stringify($.ui.logs));
  assert.equal(marker()?.open, true);
});

test('self-check: HOME unset and a session without an id are named together', async () => {
  const $ = fakeEngine({ now: T0, process: binaryScripts(), files: { [MANIFEST]: manifest } });
  $.session.id = () => Promise.reject(new Error('no session'));
  const { on, dispatch } = fakeOn($, { surface: SURFACE });
  register(on, {});
  await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({
    cwd: '/home/user/project',
  }));
  await settle();
  const line = $.ui.logs.find((l) => l.startsWith('cctop: plugin '));
  assert.ok(line !== undefined, JSON.stringify($.ui.logs));
  assert.match(line, /self-check failed: \$\.env\.get\("HOME"\) is unset: no marker can be written; \$\.session\.id\(\) failed: no session — /);
});

test('session.stop ends the running turn at once, polls now and returns next(e) unchanged', async () => {
  const { $, dispatch, start, command, turnStart, queries } = boot();
  await start();
  await settle();
  await command();
  await settle();
  await turnStart();
  await settle();
  const before = queries().length;
  const seen: unknown[] = [];
  const result = await dispatch('session.stop', { isTurnRunning: true }, (e: unknown) => {
    seen.push(e);
    return { isTurnRunning: true };
  });
  assert.deepEqual(result, { isTurnRunning: true }, 'the engine result comes back unchanged');
  assert.deepEqual(seen, [{ isTurnRunning: true }], 'the event reaches the core unchanged');
  await settle();
  await settle();
  assert.ok(queries().length > before, 'a Stop polls at once');
  const afterStop = queries().length;
  // The Stop's redraw is the throttle's trailing call: the surface draws it
  // on its frame (else the 2 s watch would call the pane hidden, and the
  // late render resume it). Idle cadence now (10 s), not the busy 2 s.
  $.clock.tick(300);
  await settle();
  $.clock.tick(2700);
  await settle();
  assert.equal(queries().length, afterStop, 'the busy cadence is gone');
});
