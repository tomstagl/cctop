import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement, SessionUsage } from 'claude-code';
import { fakeEngine, fakeOn, paneRender } from './harness';
import { renderToText } from './render';
import { QUERY_FIXTURES, fixture } from './fixture';
import { MODEL_KEYS, initialModel, needsRender, reduce, type Model } from '../../plugin/hooks/model';
import { register } from '../../plugin/hooks/pane';

// Issue #73: the pane asks for a render only when something it draws changed.
const T0 = Date.UTC(2026, 11, 21, 12, 0, 0);

function loaded(): Model {
  let m = reduce(initialModel(), { type: 'binary', binary: 'present' });
  m = reduce(m, { type: 'round', answers: { summary: fixture('summary'), tools: fixture('tools') }, answered: ['summary', 'tools'] });
  return { ...m, open: true };
}

test('needsRender: bookkeeping alone draws nothing', () => {
  const m = loaded();
  assert.equal(needsRender(m, reduce(m, { type: 'tick', at: T0 + 10_000, ok: true })), false, 'tick');
  assert.equal(needsRender(m, { ...m, renderedAt: T0 }), false, 'renderedAt');
  assert.equal(needsRender(m, { ...m, usageAt: T0 }), false, 'usageAt');
  assert.equal(needsRender(m, reduce(m, { type: 'breakdown.read', at: T0 })), false, 'lastBreakdownAt');
  assert.equal(needsRender(m, reduce(m, { type: 'coach.toasted', key: 'A01:1', turn: 1 })), false, 'coachToasted');
  assert.equal(needsRender(m, m), false, 'the same model');

  assert.equal(needsRender(m, reduce(m, { type: 'query', verb: 'tools', data: { tools: [] } })), true, 'a new answer');
  assert.equal(needsRender(m, { ...m, view: 'files' }), true, 'view');
  assert.equal(needsRender(m, reduce(m, { type: 'stale', stale: true })), true, 'stale');
});

test('MODEL_KEYS names every key of a model', () => {
  assert.deepEqual(Object.keys(initialModel()).sort(), Object.keys(MODEL_KEYS).sort());
});

test('reduce: a round with nothing new is the same model', () => {
  const m = loaded();
  assert.equal(reduce(m, { type: 'round', answers: {}, answered: [] }), m);
  assert.equal(reduce(m, { type: 'round', answers: {}, answered: ['tools'] }), m, 'an answer already applied, no error to clear');

  // A verb that failed and answers its old text again: the error goes, the answer stays the same object.
  const failed = reduce(m, { type: 'query.failed', verb: 'tools', error: 'exit 2' });
  const again = reduce(failed, { type: 'round', answers: {}, answered: ['tools'] });
  assert.equal(again.queryErrors.tools, undefined);
  assert.equal(again.query, failed.query);
  assert.equal(needsRender(failed, again), true, 'the footer line goes');
});

test('reduce: usage with the same figures changes only usageAt', () => {
  const usage: SessionUsage = { startedAt: T0, context: { tokens: 1000, window: 200_000 }, rateLimits: [] };
  const m1 = reduce(loaded(), { type: 'usage', usage, at: T0 });
  const same = JSON.parse(JSON.stringify(usage)) as SessionUsage;
  const m2 = reduce(m1, { type: 'usage', usage: same, at: T0 + 5000 });
  assert.equal(needsRender(m1, m2), false);
  assert.equal(m2.usage, m1.usage, 'the figures stay the same object');
  assert.equal(m2.usageAt, T0 + 5000);
  assert.equal(m2.query, m1.query);

  const moved = reduce(m2, { type: 'usage', usage: { ...same, context: { tokens: 2000, window: 200_000 } }, at: T0 + 6000 });
  assert.equal(needsRender(m2, moved), true);
});

// Through the hooks: the pane open, docked, the binary present (single verbs).
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
const HELP = `Commands:\n${['summary', 'tools', 'files', 'agents', 'advice', 'events'].map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

async function bootOpen() {
  const process: Record<string, ProcessRunResult> = { 'cctop --version': ok('cctop 0.12.0\n'), 'cctop query --help': ok(HELP) };
  for (const verb of QUERY_FIXTURES) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, process });
  const { on, dispatch, dispatchStream } = fakeOn($, { surface: { columns: 160, bodyColumns: 72 } });
  register(on, {});
  // Plain reads only: the spool's `{ breakdown }` read after a turn is not one.
  let reads = 0;
  const usage = $.session.usage.bind($.session);
  $.session.usage = ((options?: unknown) => {
    if (options === undefined) reads += 1;
    return usage(options as never);
  }) as typeof $.session.usage;
  await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
  await settle();
  await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  await settle();
  $.clock.tick(1000);
  await settle();
  const turnStart = () => dispatch('turn.start', { text: 'hi', turnId: 't1' }, () => ({ turnId: 't1' }));
  const step = (index: number, agentId?: string, text = 'secret words of the model') =>
    dispatchStream<Record<string, unknown>>(
      'turn.step',
      { turnId: 't1', index, model: 'claude-sonnet-5', messageCount: 3, ...(agentId === undefined ? {} : { agentId }) },
      [{ kind: 'text', index: 0, text }, { kind: 'engine', ref: 7 }],
      { turnId: 't1', index, text, toolUses: [] },
    );
  const measure = (context: { tokens: number; window: number }) =>
    dispatch('session.measure', { context, rateLimits: [], changed: ['context'] }, () => ({ changed: ['context'] }));
  const render = async (placement: 'dock' | 'inline' = 'dock') =>
    renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { placement, bodyColumns: 72 })), 72);
  return { $, dispatch, turnStart, step, measure, render, reads: () => reads };
}

test('busy for 10 s reads usage once per main step, not once a second', async () => {
  const { $, turnStart, step, reads } = await bootOpen();
  const opened = reads();
  assert.ok(opened >= 1, 'the open reads usage once');
  await turnStart();
  for (let i = 0; i < 10; i++) {
    $.clock.tick(1000);
    await settle();
  }
  assert.equal(reads(), opened, 'no reads on a timer while busy');
  for (let i = 0; i < 3; i++) {
    await step(i);
    await settle();
  }
  assert.equal(reads(), opened + 3, 'one read per main step');
});

test("a subagent's step reads nothing", async () => {
  const { turnStart, step, reads } = await bootOpen();
  await turnStart();
  const before = reads();
  await step(0, 'agent-1');
  await settle();
  assert.equal(reads(), before);
});

test("a step's stream passes through untouched and nothing keeps its text", async () => {
  const { $, dispatch, turnStart, step } = await bootOpen();
  await turnStart();
  const out = await step(0);
  assert.deepEqual(out.yielded, [{ kind: 'text', index: 0, text: 'secret words of the model' }, { kind: 'engine', ref: 7 }]);
  assert.deepEqual(out.result, { turnId: 't1', index: 0, text: 'secret words of the model', toolUses: [] });
  await settle();
  assert.ok(!($.fs.files.get(MARKER) ?? '').includes('secret'), 'the marker');
  for (const view of ['coach', 'overview', 'tools', 'agents', 'files', 'events', 'advisor']) {
    await dispatch('command.run', { command: 'cctop-pane', args: view, origin: 'person' });
    await settle();
    const rows = renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { bodyColumns: 72 })), 72);
    assert.ok(!rows.join('\n').includes('secret'), view);
  }
});

test('session.measure applies the figures without a read, and the same figures draw nothing', async () => {
  const { $, measure, render, reads } = await bootOpen();
  const before = reads();
  await measure({ tokens: 1000, window: 200_000 });
  await settle();
  const rows = await render('inline');
  assert.ok(rows.some((r) => r.includes('context 1k / 200k')), JSON.stringify(rows));
  assert.equal(reads(), before, 'pushed, not read');
  $.clock.tick(5000);
  await settle();
  const invalidates = $.ui.invalidates['ui.render'] ?? 0;
  await measure({ tokens: 1000, window: 200_000 });
  await settle();
  $.clock.tick(1000);
  await settle();
  assert.equal($.ui.invalidates['ui.render'] ?? 0, invalidates, 'the same figures ask for no render');
});

test('no usage timer is ever armed', async () => {
  const { $, turnStart } = await bootOpen();
  const pending = $.clock.pending();
  await turnStart();
  await settle();
  // The only timer a busy turn adds is the shown pane's clock step, which
  // reads no usage (the test above counts the reads).
  assert.equal($.clock.pending(), pending + 1, "the poller's timer is replaced; the clock step is added");
});

// A measure builds its reading in its own key order; a read of the same
// moment from `$.session.usage()` lists the keys otherwise. The same figures
// in another order are the same figures: nothing drawn changes.
test('reduce: usage with the same figures in another key order changes only usageAt', () => {
  const measured = {
    startedAt: 0,
    context: { usedTokens: 1200, windowTokens: 1_000_000 },
    rateLimits: [{ kind: 'five_hour', usedFraction: 0.4 }],
    cost: { usd: 1.25 },
  } as unknown as SessionUsage;
  const read = {
    cost: { usd: 1.25 },
    rateLimits: [{ usedFraction: 0.4, kind: 'five_hour' }],
    context: { windowTokens: 1_000_000, usedTokens: 1200 },
    startedAt: 0,
  } as unknown as SessionUsage;
  const m = reduce(loaded(), { type: 'usage', usage: measured, at: T0 });
  const next = reduce(m, { type: 'usage', usage: read, at: T0 + 1000 });
  assert.equal(next.usage, m.usage);
  assert.equal(next.usageAt, T0 + 1000);
  assert.equal(needsRender(m, next), false);
});

// #72 steps the shown clock by the second while the main turn is busy, and
// the pane draws the turn's elapsed time in seconds (header, running tool).
// With the 1 s usage timer gone nothing else redraws it between rounds, and
// with no binary nothing at all: a busy, shown pane asks for one render per
// second, the due clock step, and reads nothing for it.
test('a busy, shown pane redraws once a second for its clock and reads nothing', async () => {
  const { $, turnStart, render, reads } = await bootOpen();
  await turnStart();
  await settle();
  const first = (await render('inline')).join('\n');
  const before = { invalidates: $.ui.invalidates['ui.render'] ?? 0, reads: reads() };
  for (let i = 0; i < 6; i++) {
    $.clock.tick(1000);
    await settle();
  }
  assert.ok(($.ui.invalidates['ui.render'] ?? 0) - before.invalidates >= 5, String(($.ui.invalidates['ui.render'] ?? 0) - before.invalidates));
  assert.equal(reads(), before.reads, 'the tick reads no usage');
  assert.notEqual((await render('inline')).join('\n'), first, 'the elapsed time moved');
});

test('a waiting or idle pane gets no per-second redraw', async () => {
  for (const status of ['waiting', 'idle'] as const) {
    const { $, dispatch, turnStart } = await bootOpen();
    await turnStart();
    await dispatch('session.state', { status }, () => ({}));
    for (let i = 0; i < 3; i++) {
      $.clock.tick(1000);
      await settle();
    }
    const before = $.ui.invalidates['ui.render'] ?? 0;
    for (let i = 0; i < 6; i++) {
      $.clock.tick(1000);
      await settle();
    }
    assert.ok(($.ui.invalidates['ui.render'] ?? 0) - before <= 1, `${status}: ${($.ui.invalidates['ui.render'] ?? 0) - before}`);
  }
});

// A reload (`register` again, the module state reset) mid-turn leaves none
// of the old load's timers running, the clock step among them.
test('register again mid-turn cancels the clock step with the other timers', async () => {
  const { $, turnStart } = await bootOpen();
  await turnStart();
  await settle();
  assert.ok($.clock.pending() >= 3, 'poller, heartbeat and clock step');
  register(fakeOn($, { surface: { columns: 160, bodyColumns: 72 } }).on, {});
  assert.equal($.clock.pending(), 0);
});
