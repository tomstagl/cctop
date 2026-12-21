import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { fakeEngine, fakeOn, paneRender, type FakeSurface } from './harness';
import { renderToText } from './render';
import { QUERY_FIXTURES, fixture } from './fixture';
import { HIDDEN_STATUS, QUERY_VERBS } from '../../plugin/hooks/model';
import { IDLE_POLL_MS } from '../../plugin/hooks/poller';
import { HEARTBEAT_MS, HIDDEN_AFTER_MS, VISIBILITY_PROBE_MS, register } from '../../plugin/hooks/pane';

// Issue #73: a pane that is open but not shown does no work nobody sees. It
// starts no `cctop` process, apart from one coach-and-summary round when a
// main turn ends; it polls at once when it is shown again; and its marker
// stays fresh, so `cctop split` and `cctop pane status` still see it open.
const T0 = Date.UTC(2026, 11, 21, 12, 0, 0);
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

const VERBS = QUERY_VERBS.filter((v) => v !== 'overview');
const help = (round: boolean) =>
  `Commands:\n${[...(round ? ['round'] : []), ...VERBS].map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const roundKey = (verbs: readonly string[]) => `cctop query round --verbs ${verbs.join(',')} --session ${SESSION} --surface pane`;
const roundAnswer = (verbs: readonly string[]) => ok(JSON.stringify({ schema: 1, answers: Object.fromEntries(verbs.map((v) => [v, fixture(v)])), errors: {} }));

// The pane open on Tools (the overview's own verb is not polled there), docked.
async function boot(opts: { round?: boolean } = {}) {
  const round = opts.round ?? true;
  const process: Record<string, ProcessRunResult> = { 'cctop --version': ok('cctop 0.12.0\n'), 'cctop query --help': ok(help(round)) };
  for (const verb of QUERY_FIXTURES) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  for (const verbs of [VERBS, VERBS.filter((v) => v !== 'advice'), ['summary', 'coach']]) process[roundKey(verbs)] = roundAnswer(verbs);
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, process });
  const surface: FakeSurface = { columns: 160, bodyColumns: 72 };
  const { on, dispatch, dispatchStream } = fakeOn($, { surface });
  register(on, {});
  await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
  await settle();
  await dispatch('command.run', { command: 'cctop-pane', args: 'tools', origin: 'person' });
  await settle();
  await settle();
  $.clock.tick(1000);
  await settle();
  const queries = () => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] !== '--help' && argv[2] !== 'config');
  const marker = () => JSON.parse($.fs.files.get(MARKER) ?? 'null') as Record<string, unknown> | null;
  // Advances the clock in slices, each due timer settling before the next.
  const advance = async (ms: number, step = 1000) => {
    for (let left = ms; left > 0; left -= step) {
      $.clock.tick(Math.min(step, left));
      await settle();
    }
  };
  const compact = () => dispatch('session.compact', { trigger: 'auto', messages: [] }, () => ({}));
  const turnStart = (agentId?: string) => dispatch('turn.start', { text: 'hi', turnId: 't1', ...(agentId ? { agentId } : {}) }, () => ({ turnId: 't1' }));
  const turnComplete = (agentId?: string) =>
    dispatch('turn.complete', { answer: 'ok', durationMs: 900, isAborted: false, turnId: 't1', reason: 'answer', ...(agentId ? { agentId } : {}) }, () => ({ text: 'ok' }));
  const state = (status: 'busy' | 'waiting' | 'idle') => dispatch('session.state', { status }, () => ({}));
  const render = async () => renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { bodyColumns: 72 })), 72);
  // /diff takes the dock: nothing draws the pane, and the next drawn change runs the watch out.
  const hideByDiff = async () => {
    surface.hidden = true;
    await compact();
    await settle();
    await advance(HIDDEN_AFTER_MS);
  };
  return { $, dispatch, dispatchStream, surface, queries, marker, advance, compact, turnStart, turnComplete, state, render, hideByDiff };
}

test('a pane hidden by /diff starts no cctop process while idle', async () => {
  const p = await boot();
  await p.hideByDiff();
  assert.deepEqual(p.$.ui.statuses, [HIDDEN_STATUS]);
  const before = p.queries().length;
  await p.advance(300_000, 5000);
  assert.equal(p.queries().length, before, 'no query in five minutes');
});

test('a hidden pane runs one coach-and-summary round when a main turn ends', async () => {
  const p = await boot();
  await p.hideByDiff();
  const before = p.queries().length;
  await p.turnStart();
  await p.state('busy');
  await p.turnStart('agent-1');
  await p.turnComplete('agent-1');
  await settle();
  assert.equal(p.queries().length, before, "a subagent's end asks nothing");
  await p.turnComplete();
  await p.state('idle');
  await settle();
  await settle();
  const asked = p.queries().slice(before);
  assert.equal(asked.length, 1, JSON.stringify(asked));
  assert.deepEqual(asked[0]?.slice(0, 5), ['cctop', 'query', 'round', '--verbs', 'summary,coach']);
  await p.advance(60_000, 5000);
  assert.equal(p.queries().length, before + 1, 'and nothing after it');
});

test('without the round and without session.state: two single verbs at the turn end', async () => {
  const p = await boot({ round: false });
  await p.hideByDiff();
  const before = p.queries().length;
  await p.turnStart();
  await p.turnComplete();
  await settle();
  await settle();
  assert.deepEqual(
    p.queries().slice(before).map((argv) => argv[2]),
    ['summary', 'coach'],
  );
});

test('showing it again refreshes within one interval', async () => {
  const p = await boot();
  await p.hideByDiff();
  await p.advance(60_000, 5000);
  const before = p.queries().length;
  // /diff hidden again: the dock mounts the pane and asks for its tree.
  p.surface.hidden = false;
  const rows = await p.render();
  await settle();
  await settle();
  const asked = p.queries().slice(before);
  assert.equal(asked.length, 1, 'a full round at once, 0 ms after the render');
  assert.equal(asked[0]?.[4], VERBS.join(','));
  await p.advance(IDLE_POLL_MS);
  assert.equal(p.queries().length, before + 2, 'the timer runs again');
  assert.equal(p.$.ui.statuses.at(-1), undefined, 'the status line is cleared');
  assert.ok(!rows.join('\n').includes('cctop query stale'), JSON.stringify(rows));
  assert.ok(!(await p.render()).join('\n').includes('cctop query stale'));
});

test('a pane listed as not shown counts as hidden, with no status line', async () => {
  const p = await boot();
  p.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: false, isFocused: false, isPlaced: true }];
  await p.advance(HEARTBEAT_MS);
  assert.equal(p.marker()?.visibility, 'hidden');
  assert.ok(!p.$.ui.statuses.includes(HIDDEN_STATUS), JSON.stringify(p.$.ui.statuses));
  const before = p.queries().length;
  await p.advance(120_000, 5000);
  assert.equal(p.queries().length, before, 'no query while hidden');

  p.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: true, isFocused: false, isPlaced: true }];
  await p.advance(HEARTBEAT_MS);
  await settle();
  assert.equal(p.queries().length, before + 1, 'one round once it is shown');
  assert.equal(p.marker()?.visibility, 'visible');

  // A pane waiting undrawn (placed false) is hidden too.
  p.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: false, isFocused: false, isPlaced: false }];
  await p.advance(HEARTBEAT_MS);
  assert.equal(p.marker()?.visibility, 'hidden');
});

test('a visible pane that has not invalidated for a minute is probed once', async () => {
  const p = await boot();
  const invalidates = () => p.$.ui.invalidates['ui.render'] ?? 0;
  const before = invalidates();
  await p.advance(VISIBILITY_PROBE_MS + HEARTBEAT_MS);
  assert.equal(invalidates(), before + 1, 'one probe: idle rounds with unchanged answers draw nothing');

  // A host whose panes() does not know /diff: the probe's missing render finds it.
  p.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: true, isFocused: false, isPlaced: true }];
  p.surface.hidden = true;
  await p.advance(VISIBILITY_PROBE_MS + HEARTBEAT_MS);
  assert.equal(p.marker()?.visibility, 'hidden');
  assert.deepEqual(p.$.ui.statuses, [HIDDEN_STATUS]);
});

test('a hidden pane reads no usage on a step; session.measure still applies', async () => {
  const p = await boot();
  let reads = 0;
  const usage = p.$.session.usage.bind(p.$.session);
  p.$.session.usage = ((options?: unknown) => {
    if (options === undefined) reads += 1;
    return usage(options as never);
  }) as typeof p.$.session.usage;
  await p.hideByDiff();
  await p.turnStart();
  await p.dispatchStream('turn.step', { turnId: 't1', index: 0, model: 'claude-sonnet-5', messageCount: 2 }, [], { turnId: 't1', index: 0, text: '', toolUses: [] });
  await settle();
  assert.equal(reads, 0);
  await p.dispatch('session.measure', { context: { tokens: 3000, window: 200_000 }, rateLimits: [], changed: ['context'] }, () => ({ changed: ['context'] }));
  await settle();
  p.surface.hidden = false;
  const rows = renderToText(await p.dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { placement: 'inline', bodyColumns: 72 })), 72);
  assert.ok(rows.some((r) => r.includes('context 3k / 200k')), JSON.stringify(rows));
});

test('hidden by /diff and shown again with no render: the heartbeat finds it shown and polls', async () => {
  const p = await boot();
  await p.hideByDiff();
  // /diff is a tab in front: panes() says not shown.
  await p.advance(HEARTBEAT_MS);
  const before = p.queries().length;
  // /diff hidden again, and Claude Code asks for no tree (Task 0 left this open).
  p.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: true, isFocused: false, isPlaced: true }];
  await p.advance(HEARTBEAT_MS);
  await settle();
  assert.equal(p.queries().length, before + 1, 'one full round');
  assert.equal(p.queries().at(-1)?.[4], VERBS.join(','));
  assert.equal(p.$.ui.statuses.at(-1), undefined, 'the status line is cleared');
  assert.equal(p.marker()?.visibility, 'visible');
});

test('a host whose panes() does not know /diff: a render-hidden pane is probed each heartbeat, and its render resumes it', async () => {
  const p = await boot();
  p.$.ui.panesAnswer = [{ id: 'cctop', title: 'cctop', isShown: true, isFocused: false, isPlaced: true }];
  await p.hideByDiff();
  const invalidates = () => p.$.ui.invalidates['ui.render'] ?? 0;
  const before = invalidates();
  const asked = p.queries().length;
  await p.advance(3 * HEARTBEAT_MS);
  assert.equal(invalidates(), before + 3, 'one probe per heartbeat while hidden by a missing render');
  assert.equal(p.queries().length, asked, 'and no query');
  p.surface.hidden = false;
  await p.advance(HEARTBEAT_MS);
  await settle();
  assert.equal(p.marker()?.visibility, 'visible');
  assert.equal(p.queries().length, asked + 1, 'the render resumed the poller');
});

// Trap 2 of #73: `cctop split` and `cctop pane status` count a marker
// whose heartbeat is older than 30 s as closed (src/pane.rs, src/split.rs).
test('the marker stays fresh while polling is paused', async () => {
  const p = await boot();
  await p.hideByDiff();
  const asked = p.queries().length;
  for (let i = 0; i < 24; i++) {
    await p.advance(5000);
    const now = await p.$.clock.now();
    const m = p.marker();
    assert.ok(Date.parse(String(m?.heartbeatAt)) >= now - 15_000, `${String(m?.heartbeatAt)} at ${new Date(now).toISOString()}`);
    assert.equal(m?.open, true);
    assert.equal(m?.visibility, 'hidden');
  }
  assert.equal(p.queries().length, asked, 'no query meanwhile');
});

test('the heartbeat stops with the pane', async () => {
  const p = await boot();
  await p.advance(25_000);
  await p.dispatch('ui.close', { id: 'cctop', origin: { kind: 'person' } });
  await settle();
  const closed = p.marker();
  assert.equal(closed?.open, false);
  await p.advance(60_000, 5000);
  assert.equal(p.marker()?.heartbeatAt, closed?.heartbeatAt, 'no write after the close');
  assert.equal(p.marker()?.open, false);
  assert.equal(p.$.clock.pending(), 0);
});

// The pane opened while /diff holds the dock, before `cctop --version`
// answered: the open finds it hidden while no poller runs yet. The poller
// the late answer starts must come up paused, and stay so, not run at full
// cadence behind /diff.
test('a pane hidden before the binary answered starts its poller paused', async () => {
  let answer: (r: ProcessRunResult) => void = () => {};
  const version = new Promise<ProcessRunResult>((resolve) => (answer = resolve));
  const process: Record<string, ProcessRunResult | (() => Promise<ProcessRunResult>)> = { 'cctop --version': () => version, 'cctop query --help': ok(help(true)) };
  for (const verb of QUERY_FIXTURES) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  for (const verbs of [VERBS, VERBS.filter((v) => v !== 'advice'), ['summary', 'coach']]) process[roundKey(verbs)] = roundAnswer(verbs);
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, process });
  const surface: FakeSurface = { columns: 160, bodyColumns: 72, hidden: true };
  const { on, dispatch } = fakeOn($, { surface });
  register(on, {});
  await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
  await settle();
  const opened = dispatch('command.run', { command: 'cctop-pane', args: 'tools', origin: 'person' });
  for (let i = 0; i < 3; i++) {
    $.clock.tick(500);
    await settle();
  }
  await opened;
  const queries = () => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] !== '--help' && argv[2] !== 'config').length;
  const before = queries();
  answer(ok('cctop 0.12.0\n'));
  await settle();
  await settle();
  for (let i = 0; i < 120; i++) {
    $.clock.tick(1000);
    await settle();
  }
  assert.equal(JSON.parse($.fs.files.get(MARKER) ?? 'null')?.visibility, 'hidden');
  assert.equal(queries() - before, 0, 'no round while hidden');
  // Shown again: the heartbeat finds it shown, and a full round runs.
  surface.hidden = false;
  for (let i = 0; i < HEARTBEAT_MS / 1000 + 1; i++) {
    $.clock.tick(1000);
    await settle();
  }
  assert.ok(queries() - before >= 1, 'polls once shown again');
});

// A close that lands while the open waits on the session id (`sync`): the
// open must not go on to start the poller, the heartbeat and a usage read
// on a pane that is closed. Nothing runs after; the marker says closed.
test('a close during the open leaves no poller, heartbeat or clock behind', async () => {
  const p = await boot();
  await p.dispatch('ui.close', { id: 'cctop', origin: 'person' }, () => ({}));
  await settle();
  let release: () => void = () => {};
  const gate = new Promise<void>((resolve) => (release = resolve));
  const id = p.$.session.id.bind(p.$.session);
  p.$.session.id = (async () => {
    await gate;
    return id();
  }) as typeof p.$.session.id;
  const opened = p.dispatch('command.run', { command: 'cctop-pane', args: 'tools', origin: 'person' });
  for (let i = 0; i < 5; i++) await settle();
  await p.dispatch('ui.close', { id: 'cctop', origin: 'person' }, () => ({}));
  await settle();
  release();
  await p.advance(1000);
  await opened;
  const before = p.queries().length;
  await p.advance(30_000);
  assert.equal(p.queries().length, before, 'no round after the close');
  assert.equal(p.$.clock.pending(), 0, 'no timer left');
  assert.equal(p.marker()?.open, false);
});

// A /clear while hidden follows the new session id with the hidden pane's
// round (coach and summary), not a full one: the full round waits for the
// pane to be shown again.
test('a /clear while hidden asks only the coach and the summary of the new session', async () => {
  const p = await boot();
  await p.hideByDiff();
  const before = p.$.process.calls.length;
  p.$.session.scripted.id = 'next-session';
  await p.turnStart();
  await p.advance(3000);
  const asked = p.$.process.calls.slice(before).filter((argv) => argv[1] === 'query' && argv[2] !== '--help' && argv[2] !== 'config');
  assert.ok(asked.length >= 1, 'the new session is read');
  for (const argv of asked) assert.match(argv.join(' '), /--verbs (summary,coach|coach,summary) --session next-session/, argv.join(' '));
});
