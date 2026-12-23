import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { RenderElement, SessionUsage, ToolCallResult } from 'claude-code';
import { fakeElements, fakeEngine, fakeOn, paneRender, type FakeEngine } from './harness';
// The engine as the tests see it: fullscreen at 160 columns, the pane docked 72 wide.
const SURFACE = { columns: 160, bodyColumns: 72 };
import { renderToText } from './render';
import { fixture } from './fixture';
import { BREAKDOWN_DEBOUNCE_MS, breakdownDue, HISTORY_TURNS, initialModel, outcomeText, percentile, reduce, turnRunning, usageRows, type Action, type Model } from '../../plugin/hooks/model';
import { renderOverview } from '../../plugin/hooks/views/overview';
import { register } from '../../plugin/hooks/pane';

const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);

function run(actions: Action[], from: Model = initialModel()): Model {
  return actions.reduce(reduce, from);
}

// The scripted sequence the story prescribes: start, three tool calls (one
// an error; results of 400, 4000 and 40 chars), a compaction, completion.
const SEQUENCE: Action[] = [
  { type: 'session.start', at: T0 },
  { type: 'turn.start', at: T0 + 100 },
  { type: 'tool.start', name: 'Bash', at: T0 + 200 },
  { type: 'tool.end', name: 'Bash', startedAt: T0 + 200, at: T0 + 500, isError: false, resultChars: 400 },
  { type: 'tool.start', name: 'Bash', at: T0 + 600 },
  { type: 'tool.end', name: 'Bash', startedAt: T0 + 600, at: T0 + 2600, isError: true, resultChars: 4000 },
  { type: 'tool.start', name: 'Bash', at: T0 + 2700 },
  { type: 'tool.end', name: 'Bash', startedAt: T0 + 2700, at: T0 + 2750, isError: false, resultChars: 40 },
  { type: 'session.compact' },
  { type: 'turn.complete', at: T0 + 3000, durationMs: 2900, reason: 'answer' },
];

test('the scripted sequence yields the expected counts', () => {
  const model = run(SEQUENCE);
  const bash = model.tools.Bash;
  assert.equal(bash.calls, 3);
  assert.equal(bash.errors, 1);
  assert.deepEqual(bash.durationsMs, [300, 2000, 50]);
  assert.equal(percentile(bash.durationsMs, 0.5), 300);
  // ceil(400/4) + ceil(4000/4) + ceil(40/4)
  assert.equal(bash.tokensToCtx, 1110);
  assert.equal(model.compactions, 1);
  assert.equal(model.turn.number, 1);
  assert.equal(model.turn.state, 'idle');
  assert.equal(model.turn.lastDurationMs, 2900);
  assert.equal(model.turn.lastReason, 'answer');
  assert.equal(model.turn.runningTool, null);
});

test('reduce is pure: the input model is untouched', () => {
  const before = initialModel();
  const snapshot = JSON.stringify(before);
  run(SEQUENCE, before);
  assert.equal(JSON.stringify(before), snapshot);
});

test('the running tool is the latest started until its own end', () => {
  let model = run(SEQUENCE.slice(0, 2));
  model = reduce(model, { type: 'tool.start', name: 'Read', at: T0 + 200 });
  model = reduce(model, { type: 'tool.start', name: 'Grep', at: T0 + 210 });
  assert.deepEqual(model.turn.runningTool, { name: 'Grep', startedAt: T0 + 210 });
  // The earlier call ending does not clear the later one.
  model = reduce(model, { type: 'tool.end', name: 'Read', startedAt: T0 + 200, at: T0 + 300, isError: false, resultChars: 8 });
  assert.deepEqual(model.turn.runningTool, { name: 'Grep', startedAt: T0 + 210 });
  model = reduce(model, { type: 'tool.end', name: 'Grep', startedAt: T0 + 210, at: T0 + 400, isError: false, resultChars: 0 });
  assert.equal(model.turn.runningTool, null);
  assert.equal(model.tools.Read.tokensToCtx, 2);
  assert.equal(model.tools.Grep.tokensToCtx, 0);
});

test('percentile is nearest-rank', () => {
  assert.equal(percentile([], 0.5), 0);
  assert.equal(percentile([5], 0.5), 5);
  assert.equal(percentile([50, 2000, 300], 0.5), 300);
  assert.equal(percentile([1, 2, 3, 4], 0.95), 4);
});

test('usage rows from fixtures/usage.json', () => {
  const usage = fixture<SessionUsage>('usage');
  const model = reduce(initialModel(), { type: 'usage', usage, at: T0 });
  assert.equal(model.usageAt, T0);
  const rows = usageRows(model.usage!, T0);
  assert.deepEqual(rows, [
    { key: 'context_size', label: 'Context', value: '396k / 1.0M (40 %)' },
    { key: 'limit_5h', label: '5h', value: '42 %, resets in 2h 30m' },
    { key: 'limit_7d', label: '7d', value: '17 %, resets in 2d 12h' },
    { key: 'cost', label: 'Cost', value: '$9.90' },
  ]);
});

test('usage rows draw what the engine left out as ?', () => {
  const rows = usageRows({ startedAt: 0, context: { window: 200000 }, rateLimits: [] }, T0);
  assert.deepEqual(rows, [{ key: 'context_size', label: 'Context', value: '? / 200k (? %)' }]);
  const passed = usageRows(
    { startedAt: 0, context: { tokens: 50000, window: 200000 }, rateLimits: [{ kind: 'five_hour', percentUsed: 99.6, resetsAt: '2026-09-12T11:00:00Z' }] },
    T0,
  );
  assert.equal(passed[0].value, '50k / 200k (25 %)');
  assert.equal(passed[1].value, '100 %, resets in now');
});

// The hooks through the harness: a `$` whose `session.usage` counts its
// reads, a chain with a core that answers each event as the engine would.
function boot(usage?: SessionUsage) {
  const $: FakeEngine = fakeEngine({ now: T0, session: usage ? { usage } : {} });
  // `reads` counts the status line's reads; a breakdown read (the spool's) is counted apart.
  const reads = { count: 0, breakdowns: [] as (string | undefined)[] };
  const real = $.session.usage;
  $.session.usage = (args) => {
    if (args?.breakdown === undefined) reads.count += 1;
    else reads.breakdowns.push(args.breakdown);
    return real(args);
  };
  const { on, dispatch, dispatchStream } = fakeOn($, { surface: SURFACE });
  register(on, {});
  const start = () =>
    dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({
      cwd: '/home/user/project',
    }));
  const turnStart = () => dispatch('turn.start', { text: 'hi', turnId: 't1' }, () => ({ turnId: 't1' }));
  const turnComplete = (reason = 'answer') =>
    dispatch(
      'turn.complete',
      { answer: 'ok', durationMs: 2900, isAborted: false, turnId: 't1', reason },
      () => ({ text: 'ok' }),
    );
  const toolCall = (name: string, core: () => ToolCallResult | Promise<ToolCallResult>) =>
    dispatch<ToolCallResult>('tool.call', { tool: name, tool_use_id: `${name}-1`, command: 'true' }, core);
  const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
  // One main model request of the turn, its response streamed and in.
  const step = (index: number) =>
    dispatchStream('turn.step', { turnId: 't1', index, model: 'claude-sonnet-5', messageCount: 2 }, [], { turnId: 't1', index, text: '', toolUses: [] });
  return { $, dispatch, reads, start, turnStart, turnComplete, toolCall, step, settle };
}

test('usage is read once on open and once per main step; no timer, and nothing at turn.complete', async () => {
  const { $, dispatch, reads, start, turnStart, turnComplete, step, settle } = boot();
  await start();
  await settle();
  assert.equal(reads.count, 0, 'nothing is read while the pane is closed');
  assert.equal($.clock.pending(), 0, 'no timer armed while idle');
  await step(0);
  await settle();
  assert.equal(reads.count, 0, 'a step reads nothing while the pane is closed');

  await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  await settle();
  assert.equal(reads.count, 1, 'one read on open');
  // A second of quiet lets the trailing redraw of the open land, and the
  // surface's frame answers it (which stands the hidden watch down).
  $.clock.tick(1000);
  await settle();
  const idle = $.clock.pending();

  await turnStart();
  assert.equal(reads.count, 1, 'turn.start reads nothing itself');
  await settle();
  assert.equal($.clock.pending(), idle + 1, 'only the clock step is armed for the turn, no usage timer (#73)');
  $.clock.tick(3000);
  await settle();
  assert.equal(reads.count, 1, 'no reads on a timer while busy');
  await step(0);
  await step(1);
  await settle();
  assert.equal(reads.count, 3, 'one read after each main step');

  await turnComplete();
  await settle();
  assert.equal(reads.count, 3, 'nothing read at turn.complete: session.measure brings the figures');
  $.clock.tick(5000);
  await settle();
  assert.equal(reads.count, 3, 'no reads once idle');
});

test('hooks pass every result through unchanged', async () => {
  const { start, turnStart, turnComplete, toolCall, dispatch } = boot();
  assert.deepEqual(await start(), { cwd: '/home/user/project' });
  assert.deepEqual(await turnStart(), { turnId: 't1' });
  const answer: ToolCallResult = { ref: 1, result: { stdout: 'x' }, text: 'x'.repeat(400) };
  assert.equal(await toolCall('Bash', () => answer), answer);
  const compacted = { tokensBefore: 100, tokensAfter: 10 };
  assert.equal(await dispatch('session.compact', { trigger: 'auto', messages: [] }, () => compacted), compacted);
  assert.deepEqual(await turnComplete(), { text: 'ok' });
});

test('a tool that throws beneath the hook still rejects, and is logged', async () => {
  const { $, start, turnStart, toolCall } = boot();
  await start();
  await turnStart();
  await assert.rejects(toolCall('Bash', () => Promise.reject(new Error('boom'))));
  assert.ok($.ui.logs.some((l) => l.includes('tool.call failed')), JSON.stringify($.ui.logs));
});

test('the pane draws the turn, the running tool and the usage rows', async () => {
  const usage = fixture<SessionUsage>('usage');
  const { $, dispatch, start, turnStart, toolCall, settle } = boot(usage);
  await start();
  await settle();
  await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  await turnStart();
  const before = $.ui.invalidates['ui.render'] ?? 0;
  // A slow tool: render while it runs, then let it end.
  let finish: (r: ToolCallResult) => void = () => {};
  const running = toolCall('Bash', () => new Promise<ToolCallResult>((resolve) => (finish = resolve)));
  await settle();
  $.clock.tick(2000);
  // No binary answered `dashboard` yet: the engine's own header, its usage line and the wait.
  for (const columns of [50, 80]) {
    const tree = await dispatch<RenderElement>('ui.render', paneRender('cctop', columns));
    const rows = renderToText(tree, columns);
    assert.ok(rows.some((r) => r.includes('turn 1 · 0:02') && r.includes('● BUSY')), JSON.stringify(rows));
    assert.ok(rows.some((r) => r.includes('context 396k / 1.0M (40 %)')), JSON.stringify(rows));
    for (const row of rows) assert.ok([...row].length <= columns, `row wider than ${columns}: ${JSON.stringify(row)}`);
  }
  // The inline form keeps the running tool and the engine's limits.
  const inline = renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', 80, { placement: 'inline' })), 80);
  assert.ok(inline.some((r) => r.includes('● BUSY · turn 1 · 0:02')), JSON.stringify(inline));
  assert.ok(inline.some((r) => /5h 42 %, resets in 2h 29m/.test(r)), JSON.stringify(inline));
  finish({ ref: 1, result: {}, text: 'done' });
  await running;
  assert.ok(($.ui.invalidates['ui.render'] ?? 0) > before, 'model changes invalidate the open pane');
});

test('turn.complete records the context size for the sparkline, capped at HISTORY_TURNS', () => {
  const usage = (tokens: number): SessionUsage => ({ startedAt: 0, context: { tokens, window: 200_000 }, rateLimits: [] });
  let model = initialModel();
  const turn = (tokens: number | undefined): void => {
    model = reduce(model, { type: 'turn.start', at: T0 });
    if (tokens !== undefined) model = reduce(model, { type: 'usage', usage: usage(tokens), at: T0 });
    model = reduce(model, { type: 'turn.complete', at: T0 + 1000, durationMs: 1000, reason: 'answer' });
  };
  turn(undefined);
  assert.deepEqual(model.contextHistory, [], 'no usage read yet: nothing recorded');
  turn(1000);
  turn(2500);
  assert.deepEqual(model.contextHistory, [1000, 2500]);
  for (let i = 0; i < HISTORY_TURNS + 5; i++) turn(3000 + i);
  assert.equal(model.contextHistory.length, HISTORY_TURNS);
  assert.equal(model.contextHistory.at(-1), 3000 + HISTORY_TURNS + 4);
  // Console's context body is the overview object's charts (the sparkline of
  // the engine's history was the Overview's own block, which is gone with
  // the tiles); the history still feeds the engine-side usage rows.
  const withSummary = reduce(model, { type: 'query', verb: 'summary', data: fixture('summary') });
  const withDashboard = reduce(withSummary, { type: 'query', verb: 'dashboard', data: fixture('dashboard') });
  const opened = reduce(withDashboard, { type: 'overview.body', id: 'context' });
  const waiting = renderToText(renderOverview({ ...opened, binary: 'present' }, fakeElements(new Map()), 80, 'dock', T0), 80);
  assert.ok(!waiting.some((r) => r.startsWith('─── ')), JSON.stringify(waiting));
  assert.ok(waiting.includes(' waiting for cctop query overview…'), JSON.stringify(waiting));
  const drawn = reduce(opened, { type: 'query', verb: 'overview', data: fixture('overview-b') });
  const lines = renderToText(renderOverview({ ...drawn, binary: 'present' }, fakeElements(new Map()), 80, 'dock', T0), 80);
  assert.ok(lines.some((r) => r.startsWith(' Context window  142k of 1M')), JSON.stringify(lines));
  assert.equal(reduce(opened, { type: 'overview.body', id: 'context' }), opened, 'the same body is a no-op');
  const known = { ...opened, sessionId: 'a' };
  assert.equal(reduce(known, { type: 'session.id', id: 'b' }).body, 'overview', 'a new session starts on the page');
});

// Issue #2: `/clear` gives the session a new id under the running pane.
test('session.id: the first id is learned, the same id is a no-op, a new id drops the old session', () => {
  let model = run(SEQUENCE);
  model = reduce(model, { type: 'usage', usage: { startedAt: 0, context: { tokens: 90_000, window: 200_000 }, rateLimits: [] }, at: T0 });
  model = reduce(model, { type: 'binary', binary: 'present' });
  model = reduce(model, { type: 'verbs', verbs: ['summary', 'tools'], isRoundSupported: false });
  model = reduce(model, { type: 'query', verb: 'summary', data: fixture('summary') });
  model = reduce(model, { type: 'tick', at: T0 + 3000, ok: true });
  model = reduce(model, { type: 'stale', stale: true });
  model = { ...model, open: true, view: 'tools', openedAt: T0, version: '0.2.0', loadedAt: T0, contextHistory: [80_000, 90_000] };

  const learned = reduce(model, { type: 'session.id', id: 'session-a' });
  assert.equal(learned.sessionId, 'session-a');
  assert.deepEqual({ ...learned, sessionId: null }, model, 'learning the id changes nothing else');
  assert.equal(reduce(learned, { type: 'session.id', id: 'session-a' }), learned, 'the same id again is the same model');

  const rotated = reduce(learned, { type: 'session.id', id: 'session-b' });
  assert.equal(rotated.sessionId, 'session-b');
  // The old session's figures go: the engine's bookkeeping and the query JSON alike.
  assert.equal(rotated.usage, null);
  assert.equal(rotated.usageAt, null);
  assert.deepEqual(rotated.tools, {});
  assert.equal(rotated.compactions, 0);
  assert.deepEqual(rotated.query, {});
  assert.equal(rotated.queryAt, null);
  assert.equal(rotated.stale, false);
  assert.deepEqual(rotated.contextHistory, []);
  assert.deepEqual(rotated.turn, { ...learned.turn, number: 0, lastDurationMs: null, lastReason: null });
  // The pane's own state, the binary and its verbs are the process's and stay.
  for (const key of ['open', 'view', 'openedAt', 'version', 'loadedAt', 'binary', 'verbs', 'modelName', 'placement'] as const) {
    assert.deepEqual(rotated[key], learned[key], key);
  }

  // A turn running at the rotation is the new session's first.
  const busy = reduce(learned, { type: 'turn.start', at: T0 + 5000 });
  const rotatedBusy = reduce(busy, { type: 'session.id', id: 'session-b' });
  assert.equal(rotatedBusy.turn.number, 1);
  assert.equal(rotatedBusy.turn.state, 'busy');
  assert.equal(rotatedBusy.turn.startedAt, T0 + 5000);
});

test('charts.palette: a new side is a new model, the same side the same one, and a new session keeps it', () => {
  const m = reduce(initialModel(), { type: 'session.id', id: 'session-a' });
  assert.equal(m.palette, 'dark');
  assert.equal(reduce(m, { type: 'charts.palette', palette: 'dark' }), m);
  const light = reduce(m, { type: 'charts.palette', palette: 'light' });
  assert.equal(light.palette, 'light');
  assert.equal(reduce(light, { type: 'session.id', id: 'session-b' }).palette, 'light');
});

test('agents.run opens a run and closes it; a new session id closes it', () => {
  const learned = reduce(initialModel(), { type: 'session.id', id: 'session-a' });
  assert.equal(learned.openRun, null);
  const opened = reduce(learned, { type: 'agents.run', run: 'wf_0aa065ff-0a0' });
  assert.equal(opened.openRun, 'wf_0aa065ff-0a0');
  assert.equal(reduce(opened, { type: 'agents.run', run: null }).openRun, null);
  assert.equal(reduce(opened, { type: 'session.id', id: 'session-a' }).openRun, 'wf_0aa065ff-0a0', 'the same id keeps it');
  assert.equal(reduce(opened, { type: 'session.id', id: 'session-b' }).openRun, null);
});

test('a widget render is laid out as inline', () => {
  const render = (placement: 'inline' | 'widget'): Action => ({ type: 'render', placement, bodyColumns: 60, viewportColumns: 120, at: 0 });
  const inline = run([render('inline')]);
  const widget = run([render('widget')]);
  assert.equal(widget.placement, 'widget');
  assert.deepEqual({ ...widget, placement: 'inline' }, inline);
  assert.equal(outcomeText(widget), outcomeText(inline));
  const draw = (model: Model): string[] => renderToText(renderOverview(model, fakeElements(new Map()), 60, model.placement, T0), 60);
  assert.deepEqual(draw(widget), draw(inline));
});

test('breakdownDue: true at first, false inside the debounce, true at its end', () => {
  assert.equal(BREAKDOWN_DEBOUNCE_MS, 15_000);
  assert.equal(breakdownDue(initialModel(), T0), true);
  const read = reduce(initialModel(), { type: 'breakdown.read', at: T0 });
  assert.equal(read.lastBreakdownAt, T0);
  assert.equal(breakdownDue(read, T0 + 14_999), false);
  assert.equal(breakdownDue(read, T0 + 15_000), true);
});

test('turn.complete and session.compact write the breakdown spool, once per debounce, never with full', async () => {
  const usage = {
    startedAt: 0,
    context: {
      window: 200000,
      breakdown: { categories: [], totalTokens: 10, rawMaxTokens: 200000, model: 'm', memoryFiles: [], mcpTools: [], agents: [], isAutoCompactEnabled: true },
    },
    rateLimits: [],
  } as unknown as SessionUsage;
  const { $, dispatch, reads, start, turnStart, turnComplete, settle } = boot(usage);
  $.env.values.HOME = '/home/u';
  await start();
  await settle();
  await $.session.id(); // bound
  await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  await settle();
  await turnStart();
  await turnComplete();
  await settle();
  const path = Object.keys(Object.fromEntries($.fs.files)).find((f) => f.startsWith('/home/u/.cctop/context/'));
  assert.ok(path, 'the spool is written');
  assert.deepEqual(reads.breakdowns, ['summary']);
  assert.equal((JSON.parse($.fs.files.get(path) ?? '{}') as { v?: number }).v, 1);
  // The spool write runs several awaits deep, on the hook and off the timer.
  const drain = async () => {
    for (let i = 0; i < 5; i++) await settle();
  };
  await dispatch('session.compact', { trigger: 'auto', messages: [] }, () => ({ tokensBefore: 1, tokensAfter: 1 }));
  await drain();
  assert.equal(reads.breakdowns.length, 1, 'inside the debounce: no second read yet');
  $.clock.tick(15_000);
  await drain();
  assert.deepEqual(reads.breakdowns, ['summary', 'summary'], 'the skipped compaction is written when the debounce ends, with no further event');
  // However many calls land inside one debounce, one deferred write follows.
  await turnComplete();
  await dispatch('session.compact', { trigger: 'auto', messages: [] }, () => ({ tokensBefore: 1, tokensAfter: 1 }));
  await drain();
  assert.equal(reads.breakdowns.length, 2);
  $.clock.tick(15_000);
  await drain();
  assert.equal(reads.breakdowns.length, 3);
  $.clock.tick(60_000);
  await drain();
  assert.equal(reads.breakdowns.length, 3, 'nothing pending: no further read');
});

// A /clear between the breakdown read and the write: the answer describes the
// new session, so nothing is written under the old one's id.
test('a session rotated during the breakdown read writes no spool under the old id', async () => {
  const usage = {
    startedAt: 0,
    context: {
      window: 200000,
      breakdown: { categories: [], totalTokens: 10, rawMaxTokens: 200000, model: 'm', memoryFiles: [], mcpTools: [], agents: [], isAutoCompactEnabled: true },
    },
    rateLimits: [],
  } as unknown as SessionUsage;
  const { $, dispatch, start, turnStart, turnComplete, settle } = boot(usage);
  $.env.values.HOME = '/home/u';
  await start();
  await settle();
  const oldId = await $.session.id();
  await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  await settle();
  const counted = $.session.usage;
  $.session.usage = async (args) => {
    const answer = await counted(args);
    if (args?.breakdown !== undefined) {
      // The rotation lands while the breakdown read is in flight.
      $.session.scripted.id = 'rotated-session';
      await turnStart();
    }
    return answer;
  };
  await turnStart();
  await turnComplete();
  await settle();
  await settle();
  const written = [...$.fs.files.keys()].filter((f) => f.startsWith('/home/u/.cctop/context/'));
  assert.ok(!written.includes(`/home/u/.cctop/context/${oldId}.json`), `nothing under the old id: ${written.join(', ')}`);
});

// A breakdown read that fails (the spool cannot be written): one log line per
// session, the debounce starts all the same, and a turn 15 s later tries again.
test('a failed breakdown write logs once, still debounces, retries after 15 s; a rotated session logs afresh', async () => {
  const usage = {
    startedAt: 0,
    context: {
      window: 200000,
      breakdown: { categories: [], totalTokens: 10, rawMaxTokens: 200000, model: 'm', memoryFiles: [], mcpTools: [], agents: [], isAutoCompactEnabled: true },
    },
    rateLimits: [],
  } as unknown as SessionUsage;
  const { $, dispatch, reads, start, turnStart, turnComplete, settle } = boot(usage);
  $.env.values.HOME = '/home/u';
  const write = $.fs.write;
  $.fs.write = (async (path: string, text: string) => {
    if (path.includes('/.cctop/context/')) throw new Error('disk full');
    return write(path, text);
  }) as typeof write;
  const failures = () => $.ui.logs.filter((l) => l.startsWith('cctop: context breakdown spool failed')).length;
  await start();
  await settle();
  await $.session.id();
  await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  await settle();
  await turnStart();
  await turnComplete();
  await settle();
  assert.equal(failures(), 1);
  assert.equal(reads.breakdowns.length, 1);
  await turnComplete();
  await settle();
  assert.equal(reads.breakdowns.length, 1, 'the failed read still started the debounce');
  $.clock.tick(15_000);
  await turnComplete();
  await settle();
  assert.equal(reads.breakdowns.length, 2, 'a turn after 15 s tries again');
  assert.equal(failures(), 1, 'the second failure is not logged again');
  // /clear: a new id, so the next failure is the new session's first.
  $.session.scripted.id = 'rotated-session';
  await turnStart();
  await settle();
  $.clock.tick(15_000);
  await turnComplete();
  await settle();
  assert.equal(reads.breakdowns.length, 3);
  assert.equal(failures(), 2, 'a rotated session id resets the once-per-session log');
});

test('turn.stop ends a running turn with no duration; on an idle pane it changes nothing', () => {
  const done = run([
    { type: 'session.start', at: T0 },
    { type: 'turn.start', at: T0 + 100 },
    { type: 'turn.complete', at: T0 + 1100, durationMs: 1000, reason: 'answer' },
  ]);
  const running = run([{ type: 'turn.start', at: T0 + 2000 }, { type: 'tool.start', name: 'Bash', at: T0 + 2100 }], done);
  assert.equal(running.turn.state, 'busy');
  const stopped = reduce(running, { type: 'turn.stop', at: T0 + 2500 });
  assert.equal(stopped.turn.state, 'idle');
  assert.equal(stopped.turn.startedAt, null);
  assert.equal(stopped.turn.runningTool, null);
  assert.equal(stopped.turn.lastDurationMs, 1000, 'the last completed turn keeps its duration: a Stop adds none');
  assert.equal(stopped.turn.lastReason, 'answer');
  assert.equal(reduce(done, { type: 'turn.stop', at: T0 + 5000 }), done, 'no turn running: no state change, no negative duration');
});

test('the coach view opens lights and "Up next" rows in place and remembers a fill until the next turn', () => {
  let m = run([{ type: 'session.start', at: T0 }]);
  assert.equal(m.coachLight, null, 'the highest light until one is pressed');
  m = reduce(m, { type: 'coach.light', light: 'cache' });
  assert.equal(m.coachLight, 'cache');
  m = reduce(m, { type: 'coach.light', light: 'none' });
  assert.equal(m.coachLight, 'none', 'every light closed');
  assert.equal(reduce(m, { type: 'coach.light', light: 'none' }), m, 'no change, the same model');
  // An "Up next" row toggles: open, then closed by a second press; another row takes its place.
  m = reduce(m, { type: 'coach.next', id: 'A36' });
  assert.equal(m.coachNext, 'A36');
  assert.equal(reduce(m, { type: 'coach.next', id: 'A36' }).coachNext, null);
  m = reduce(m, { type: 'coach.next', id: 'A23' });
  assert.equal(m.coachNext, 'A23');
  // A fill that took: kept for the card's line, gone with the next turn.
  m = reduce(m, { type: 'coach.filled', text: '/compact ' });
  assert.equal(m.coachFilled, '/compact ');
  const next = reduce(m, { type: 'turn.start', at: T0 + 1000 });
  assert.equal(next.coachFilled, null);
  assert.equal(next.coachNext, 'A23', 'the open row stays');
  // `/clear` rotated the session: the old nudges' state goes.
  const a = reduce(m, { type: 'session.id', id: 's1' });
  const rotated = reduce(a, { type: 'session.id', id: 's2' });
  assert.equal(rotated.coachNext, null);
  assert.equal(rotated.coachFilled, null);
});

test('/clear while only a background agent runs: the new session starts at turn 0; in a turn, at 1', () => {
  const ended = run([
    { type: 'session.id', id: 's1' },
    { type: 'session.state', status: 'busy' },
    { type: 'turn.start', at: T0 },
    { type: 'turn.complete', at: T0 + 1000, durationMs: 1000, reason: 'answer' },
  ]);
  assert.equal(ended.turn.state, 'busy');
  const cleared = reduce(ended, { type: 'session.id', id: 's2' });
  assert.equal(cleared.turn.number, 0);
  assert.equal(turnRunning(cleared), false, 'the agent is no turn');
  const inTurn = reduce(ended, { type: 'turn.start', at: T0 + 2000 });
  assert.equal(reduce(inTurn, { type: 'session.id', id: 's2' }).turn.number, 1);
});

test('a turn this load did not see start: running from the first state heard until its end, never again after that', () => {
  const busy = { type: 'session.state', status: 'busy' } as const;
  const idle = { type: 'session.state', status: 'idle' } as const;
  const joined = run([busy]);
  assert.equal(turnRunning(joined), true);
  assert.equal(turnRunning(run([{ type: 'session.state', status: 'waiting' }, busy])), true, 'a prompt is part of it');
  for (const end of [idle, { type: 'turn.stop', at: T0 }, { type: 'turn.complete', at: T0, durationMs: 1, reason: 'answer' }] as const)
    assert.equal(turnRunning(run([end], joined)), false, end.type);
  assert.equal(turnRunning(run([idle, busy], joined)), false, 'a command or a background agent');
  assert.equal(turnRunning(run([idle, busy, { type: 'turn.start', at: T0 }], joined)), true);
});

test('session.state idle before or after turn.complete: idle, the last duration kept, and no new model for a state heard twice', () => {
  const busy = run([{ type: 'session.state', status: 'busy' }, { type: 'turn.start', at: T0 }]);
  const complete = { type: 'turn.complete', at: T0 + 1000, durationMs: 1000, reason: 'answer' } as const;
  const idle = { type: 'session.state', status: 'idle' } as const;
  const after = run([complete, idle], busy);
  assert.deepEqual(run([idle, complete], busy).turn, after.turn);
  assert.equal(after.turn.state, 'idle');
  assert.equal(after.turn.lastDurationMs, 1000);
  assert.equal(reduce(after, idle), after);
});
