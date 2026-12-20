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

for (const reported of [false]) {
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
    assert.equal(p.usage(), usage + 10, 'the usage timer runs on');

    await p.turnComplete();
    if (reported) await p.state('idle');
    assert.match(await p.line(), /^○ IDLE · turn 1 · —/);
    assert.equal(await p.rounds(), 1, 'a round every 10 s');
  });
}
