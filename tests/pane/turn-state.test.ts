import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { fakeEngine, fakeOn, paneRender, type ProcessScript } from './harness';
import { renderToText } from './render';
import { QUERY_FIXTURES, fixture } from './fixture';
import { register } from '../../plugin/hooks/pane';

// Issue #69: busy, waiting and idle are the main session's. A subagent raises
// turn.start and turn.complete too, and a reload in the middle of a turn
// starts from a fresh model.
const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const SESSION = 'fake-session';
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const AGENT = { agentId: 'agent-1' };

function boot(opts: { store?: Record<string, unknown>; unknown?: string[] } = {}) {
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_FIXTURES.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  for (const verb of QUERY_FIXTURES) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  const $ = fakeEngine({ now: T0, env: { HOME: '/home/user' }, process, store: opts.store });
  let lists = 0;
  const list = $.agent.list;
  $.agent.list = () => ((lists += 1), list());
  let usage = 0;
  const read = $.session.usage;
  $.session.usage = ((o?: never) => ((usage += 1), read(o))) as typeof read;
  const { on, dispatch, registrations } = fakeOn($, { surface: { columns: 160, bodyColumns: 72 }, unknown: opts.unknown });
  register(on, {});
  const start = () => dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/p' }));
  const open = async () => {
    await dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
    await settle();
  };
  const turnStart = (who: { agentId?: string } = {}) => dispatch('turn.start', { text: 'hi', turnId: 't', ...who }, () => ({ turnId: 't' }));
  const turnComplete = (who: { agentId?: string } = {}) =>
    dispatch('turn.complete', { answer: 'ok', durationMs: 900, isAborted: false, turnId: 't', reason: 'answer', ...who }, () => ({ text: 'ok' }));
  const state = (status: string, waitingFor?: string) =>
    dispatch('session.state', { status, ...(waitingFor === undefined ? {} : { waitingFor }) }, () => ({ status }));
  const advance = async (ms: number) => {
    for (let left = ms; left > 0; left -= 1000) {
      $.clock.tick(Math.min(1000, left));
      await settle();
    }
  };
  /** The inline form's first row: `● BUSY · turn 1 · 0:02 · …`. */
  const line = async () => renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', 80, { placement: 'inline' })), 80)[0] ?? '';
  const polls = (verb = 'summary') => $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] === verb).length;
  /** Rounds in the next 10 s: 5 while busy, 1 otherwise. */
  const rounds = async () => {
    const before = polls();
    await advance(10_000);
    return polls() - before;
  };
  return { $, dispatch, registrations, start, open, turnStart, turnComplete, state, advance, line, polls, rounds, lists: () => lists, usage: () => usage };
}

for (const reported of [false, true]) {
  test(`a subagent's start and end in the middle of a turn move nothing but the agent list (${reported ? 'with' : 'without'} session.state)`, async () => {
    const p = boot();
    await p.start();
    await settle();
    await p.open();
    if (reported) await p.state('busy');
    await p.turnStart();
    await p.advance(2000);
    assert.match(await p.line(), /^● BUSY · turn 1 · 0:02/);

    const lists = p.lists();
    assert.deepEqual(await p.turnStart(AGENT), { turnId: 't' });
    await p.advance(1000);
    assert.match(await p.line(), /^● BUSY · turn 1 · 0:03/, 'neither the number nor the clock');
    assert.deepEqual(await p.turnComplete(AGENT), { text: 'ok' });
    assert.match(await p.line(), /^● BUSY · turn 1 · 0:03/, 'still busy');
    await settle();
    assert.equal(p.lists(), lists + 2, 'the agent list is read at both');
    const usage = p.usage();
    assert.equal(await p.rounds(), 5, 'a round every 2 s');
    assert.equal(p.usage(), usage, 'no usage timer: the reads follow the main steps (#73)');

    await p.turnComplete();
    if (reported) await p.state('idle');
    assert.match(await p.line(), /^○ IDLE · turn 1 · —/);
    assert.equal(await p.rounds(), 1, 'a round every 10 s');
  });
}

test('a reload in the middle of a turn: the pane is busy, though session.state arrives while session.start still runs', async () => {
  const p = boot({ store: { pane: { open: true, view: 'overview' } } });
  const starting = p.start();
  await p.state('busy');
  await starting;
  await settle();
  await settle();
  assert.match(await p.line(), /^● BUSY · turn 0 · —/, 'when the turn began is not known, so no clock');
  assert.equal(await p.rounds(), 5);
  await p.turnComplete();
  await p.state('idle');
  assert.match(await p.line(), /^○ IDLE/);
});

test('a reload while a prompt waits on the person: the pane is waiting', async () => {
  const p = boot({ store: { pane: { open: true, view: 'overview' } } });
  const starting = p.start();
  await p.state('waiting', 'permission prompt');
  await starting;
  await settle();
  await settle();
  assert.match(await p.line(), /^◆ WAITING/);
});

test('a permission prompt in a turn: waiting, read at once, then at the idle cadence; the turn clock runs on', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.open();
  await p.state('busy');
  await p.turnStart();
  await p.advance(1000);
  const before = p.polls();
  await p.state('waiting', 'permission prompt');
  await settle();
  assert.equal(p.polls(), before + 1, 'one round at once');
  const usage = p.usage();
  assert.equal(await p.rounds(), 1);
  assert.equal(p.usage(), usage, 'no usage read while nothing runs');
  assert.match(await p.line(), /^◆ WAITING · turn 1 · 0:11/);
  await p.state('busy');
  assert.match(await p.line(), /^● BUSY · turn 1 · 0:11/);
  assert.equal(await p.rounds(), 5);
});

test('a background agent that outlives the turn keeps the session busy, with no turn clock and every verb read', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.open();
  await p.state('busy');
  await p.turnStart();
  await p.advance(2000);
  const during = p.polls('advice');
  await p.advance(2000);
  assert.equal(p.polls('advice'), during, 'advice waits for the end of the turn');
  await p.turnComplete();
  assert.match(await p.line(), /^● BUSY · turn 1 · —/);
  assert.equal(await p.rounds(), 5);
  assert.ok(p.polls('advice') > during);
  await p.turnComplete(AGENT);
  await p.state('idle');
  assert.match(await p.line(), /^○ IDLE · turn 1/);
});

test('a Claude Code without session.state: the plugin loads and follows the main turn', async () => {
  const p = boot({ unknown: ['session.state'] });
  await p.start();
  await settle();
  await p.open();
  assert.match(await p.line(), /^○ IDLE · turn 0/);
  await p.turnStart();
  await p.advance(1000);
  assert.match(await p.line(), /^● BUSY · turn 1 · 0:01/);
  assert.equal(await p.rounds(), 5);
  await p.turnComplete();
  assert.match(await p.line(), /^○ IDLE · turn 1/);
  assert.equal(await p.rounds(), 1);
});

test('the glob hears session.state alone: no other session event is sent to the plugin', () => {
  const globs = boot().registrations.filter((r) => r.event.includes('*'));
  assert.deepEqual(globs.map((r) => [r.event, r.matcher]), [['session.*', { status: ['busy', 'waiting', 'idle'] }]]);
});

test('a Stop ends the turn and its clock; the session stays busy until session.state says otherwise', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.open();
  await p.state('busy');
  await p.turnStart();
  await p.advance(1000);
  await p.dispatch('session.stop', { isTurnRunning: true }, () => ({ isTurnRunning: true }));
  assert.match(await p.line(), /^● BUSY · turn 1 · —/);
  await p.state('idle');
  assert.match(await p.line(), /^○ IDLE · turn 1 · —/);
  assert.equal(await p.rounds(), 1);
});

test('the first open after a load reads the advice once the session is idle, not 10 s later', async () => {
  // Branch review, finding 8: the opening command makes the session busy
  // before any turn was seen, so the first round skips the advice; idle
  // then only restarted the 10 s timer.
  const p = boot();
  await p.start();
  await settle();
  const before = p.polls('advice');
  await p.state('busy');
  await p.open();
  await p.state('idle');
  await settle();
  assert.equal(p.polls('advice'), before + 1, 'the advice at once');
});

test('the first open reads the advice at idle also when a prompt waited in between', async () => {
  // Fix review, 5: busy → waiting → idle, all before any turn was seen.
  const p = boot();
  await p.start();
  await settle();
  const before = p.polls('advice');
  await p.state('busy');
  await p.open();
  await p.state('waiting');
  await settle();
  await p.state('idle');
  await settle();
  assert.equal(p.polls('advice'), before + 1, 'the advice at idle');
});

test('opening the pane between turns reads every verb at once, though the command itself makes the session busy for a moment', async () => {
  const p = boot();
  await p.start();
  await settle();
  await p.state('busy');
  await p.open();
  await p.state('idle');
  await p.open(); // closes it
  await p.advance(1000);
  const before = p.polls('advice');
  const rounds = p.polls();
  await p.state('busy');
  await p.open();
  await p.state('idle');
  await settle();
  assert.equal(p.polls(), rounds + 1, 'one round at once');
  assert.equal(p.polls('advice'), before + 1, 'with the advice');
});
