import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ProcessRunResult, SessionUsage } from 'claude-code';
import {
  initialNotifyState,
  nudgeActions,
  noteResult,
  noteFailure,
  resetCancels,
  resetActions,
  resetFired,
  settledRules,
  type NudgeInput,
} from '../../plugin/hooks/notify';
import { fixture } from './fixture';
import { fakeEngine, fakeOn } from './harness';
import { register } from '../../plugin/hooks/pane';

const nudge = (urgency: NudgeInput['urgency'], fireId = '1', ruleId = 'A47'): NudgeInput => ({ ruleId, fireId, urgency, headline: '▸ Rate limit' });

test('one notification per NOW nudge instance, none for NEXT or LATER', () => {
  const s = initialNotifyState();
  assert.deepEqual(nudgeActions(s, nudge('NOW'), []).notify, [{ text: '▸ Rate limit', key: 'nudge-A47' }]);
  assert.deepEqual(nudgeActions(s, nudge('NOW'), []).notify, []);
  assert.equal(nudgeActions(s, nudge('NOW', '2'), []).notify.length, 1, 'a new fire notifies again');
  assert.deepEqual(nudgeActions(s, nudge('NEXT', '3', 'B'), []).notify, []);
  assert.deepEqual(nudgeActions(s, nudge('LATER', '4', 'C'), []).notify, []);
  assert.deepEqual(nudgeActions(s, null, []), { notify: [], cancel: [] });
});

test('a snooze or acted cancels the notification once, and the snoozed nudge is not notified', () => {
  const s = initialNotifyState();
  nudgeActions(s, nudge('NOW'), []);
  assert.deepEqual(nudgeActions(s, null, ['A47']).cancel, ['nudge-A47']);
  assert.deepEqual(nudgeActions(s, null, ['A47']).cancel, [], 'only once');
  assert.deepEqual(nudgeActions(s, nudge('NOW', '9'), ['A47']).notify, []);
  assert.deepEqual(nudgeActions(s, null, ['Z']).cancel, [], 'nothing sent for Z');
});

test('the reset is booked at 90 %, replaced on a new resets_at, never duplicated', () => {
  const s = initialNotifyState();
  const t = 1_000_000;
  assert.deepEqual(resetActions(s, [{ key: 'reset-5h', usedPct: 89, resetsAtMs: t + 5000 }], t), []);
  const first = resetActions(s, [{ key: 'reset-5h', usedPct: 90, resetsAtMs: t + 5000 }], t);
  assert.deepEqual(first, [{ text: 'rate limit resets now', key: 'reset-5h', at: t + 5000 }]);
  assert.deepEqual(resetActions(s, [{ key: 'reset-5h', usedPct: 95, resetsAtMs: t + 5000 }], t), []);
  assert.deepEqual(resetActions(s, [{ key: 'reset-5h', usedPct: 95, resetsAtMs: t + 9000 }], t).map((r) => r.at), [t + 9000]);
  // a reset in the past, or more than 7 days away, is never booked
  assert.deepEqual(resetActions(s, [{ key: 'reset-7d', usedPct: 99, resetsAtMs: t - 1 }], t), []);
  assert.deepEqual(resetActions(s, [{ key: 'reset-7d', usedPct: 99, resetsAtMs: t + 8 * 86_400_000 }], t), []);
});

test('no-channel or disabled stops every further call; the result is logged once per key', () => {
  const s = initialNotifyState();
  assert.equal(noteResult(s, 'nudge-A47', { isSent: true, channel: 'kitty' }), 'cctop: notify nudge-A47 sent (kitty)');
  assert.equal(noteResult(s, 'nudge-A47', { isSent: true, channel: 'kitty' }), null);
  assert.equal(s.disabled, false);
  assert.match(noteResult(s, 'reset-5h', { isSent: false, reason: 'no-channel' }) ?? '', /not sent \(no-channel\)/);
  assert.equal(s.disabled, true);
  assert.deepEqual(nudgeActions(s, nudge('NOW', '5'), []), { notify: [], cancel: [] });
  assert.deepEqual(resetActions(s, [{ key: 'reset-5h', usedPct: 99, resetsAtMs: 9e12 }], 0), []);
  assert.match(noteFailure(s, 'x', new Error('boom')) ?? '', /failed: boom/);
  assert.equal(noteFailure(s, 'x', new Error('boom')), null);
});

test('settledRules: snoozed ids, and acted ones only since the notified fire', () => {
  const s = initialNotifyState();
  nudgeActions(s, nudge('NOW', '100'), []);
  const coach = { snoozed: [{ id: 'S1' }], recent: [{ what: 'acted', id: 'A47', at_ms: 50 }, { what: 'fired', id: 'A47', at_ms: 150 }] };
  assert.deepEqual(settledRules(coach, s), ['S1']);
  coach.recent.push({ what: 'acted', id: 'A47', at_ms: 150 });
  assert.deepEqual(settledRules(coach, s), ['S1', 'A47']);
  assert.deepEqual(settledRules(null, s), []);
});

test('fire, notify, act, re-fire: the re-fire is notified and the first was cancelled', () => {
  const s = initialNotifyState();
  assert.equal(nudgeActions(s, nudge('NOW', '100'), []).notify.length, 1);
  const coach = { snoozed: [], recent: [{ what: 'acted', id: 'A47', at_ms: 150 }] };
  assert.deepEqual(nudgeActions(s, null, settledRules(coach, s, null)).cancel, ['nudge-A47']);
  const again = nudgeActions(s, nudge('NOW', '200'), settledRules(coach, s, { ruleId: 'A47', fireId: '200' }));
  assert.equal(again.notify.length, 1, 'the stale acted entry does not suppress the re-fire');
  // and the acted entry still settles the fire it followed
  assert.deepEqual(settledRules(coach, s, { ruleId: 'A47', fireId: '100' }), ['A47']);
});

test('a booking whose window fell below 90 % is taken back once', () => {
  const s = initialNotifyState();
  resetActions(s, [{ key: 'reset-5h', usedPct: 95, resetsAtMs: 5000 }], 0);
  assert.deepEqual(resetCancels(s, [{ key: 'reset-5h', usedPct: 40 }]), ['reset-5h']);
  assert.deepEqual(resetCancels(s, [{ key: 'reset-5h', usedPct: 40 }]), []);
});

// The pane end to end, with a fake `$.ui.notify`.
const SESSION = 'fake-session';
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const HELP = `Commands:\n${['summary', 'dashboard', 'coach', 'tools', 'files', 'agents', 'advice', 'events'].map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const repo = join(__dirname, '..', '..', '..');
const idle = JSON.parse(readFileSync(join(repo, 'tests', 'pane', 'fixtures', 'coach-idle.json'), 'utf8')) as { nudge: Record<string, unknown> };
const nowCoach = (cls: string, fired: number) => ({ ...idle, nudge: { ...idle.nudge, class: cls, id: 'A47', line1: '▸ Rate limit (session)', fired_at_ms: fired } });

async function boot(coach: unknown, env: Record<string, string>, usage?: SessionUsage, open = true) {
  const script: Record<string, ProcessRunResult> = {
    'cctop --version': ok('cctop 0.2.0\n'),
    'cctop query --help': ok(HELP),
    [`cctop query coach --session ${SESSION} --surface pane`]: ok(JSON.stringify(coach)),
  };
  for (const verb of ['summary', 'dashboard', 'tools', 'files', 'agents', 'advice', 'events'] as const) {
    script[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  }
  const $ = fakeEngine({ process: script, env, ...(usage ? { session: { usage } } : {}) });
  const { on, dispatch } = fakeOn($, { surface: { columns: 160, bodyColumns: 72 } });
  register(on, {});
  await dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/home/user/project' }));
  await settle();
  if (open) {
    await dispatch('command.run', { command: 'cctop-pane', args: 'coach', origin: { kind: 'composer' } });
    await settle();
    await settle();
  }
  return { $, dispatch };
}

test('off without CCTOP_PANE_NOTIFY=1: a NOW nudge notifies nothing', async () => {
  const { $ } = await boot(nowCoach('NOW', 1), {});
  assert.deepEqual($.ui.notifies, []);
});

test('on: a NOW nudge notifies once, a NEXT one not at all, and a snooze cancels it', async () => {
  const { $ } = await boot(nowCoach('NOW', 1), { CCTOP_PANE_NOTIFY: '1' });
  assert.deepEqual($.ui.notifies, [{ text: '▸ Rate limit (session)', options: { title: 'cctop', key: 'nudge-A47' } }]);
  $.clock.tick(10_000);
  await settle();
  assert.equal($.ui.notifies.length, 1, 'the same fire again: nothing');
  $.process.script[`cctop query coach --session ${SESSION} --surface pane`] = ok(JSON.stringify({ ...nowCoach('NOW', 1), nudge: null, snoozed: [{ id: 'A47', family: 'x', turns_left: 5 }] }));
  $.clock.tick(10_000);
  await settle();
  await settle();
  assert.deepEqual($.ui.cancels, ['nudge-A47']);
  const next = await boot(nowCoach('NEXT', 1), { CCTOP_PANE_NOTIFY: '1' });
  assert.deepEqual(next.$.ui.notifies, []);
});

const rl = (pct: number, at: number) =>
  ({ startedAt: 0, context: { window: 200000 }, rateLimits: [{ kind: 'five_hour', percentUsed: pct, resetsAt: new Date(at).toISOString() }] }) as unknown as SessionUsage;
// A main turn, and the measurement Claude Code raises after it: the usage
// figures arrive by `session.measure` (#73), not by a read.
const turn = async (dispatch: Awaited<ReturnType<typeof boot>>['dispatch'], $: Awaited<ReturnType<typeof boot>>['$']) => {
  await dispatch('turn.start', {}, () => ({}));
  await dispatch('turn.complete', { durationMs: 1, reason: 'end_turn' }, () => ({}));
  const { context, rateLimits } = $.session.scripted.usage;
  await dispatch('session.measure', { context, rateLimits, changed: ['context', 'rateLimits'] }, () => ({ changed: ['context'] }));
  await settle();
  await settle();
};
const NOTIFY = { CCTOP_PANE_NOTIFY: '1' };

test('on: a reset at 90 % sends nothing when booked, once at the reset time, with untilBack and no `at`', async () => {
  const at = Date.UTC(2026, 8, 12, 15, 0, 0);
  const { $, dispatch } = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at));
  await turn(dispatch, $);
  await turn(dispatch, $);
  assert.deepEqual($.ui.notifies, [], 'a terminal raises at once: nothing is sent before the reset');
  $.clock.tick(3 * 3600_000 - 1000);
  assert.deepEqual($.ui.notifies, []);
  $.clock.tick(1000);
  await settle();
  assert.deepEqual($.ui.notifies, [{ text: 'rate limit resets now', options: { title: 'cctop', key: 'reset-5h', untilBack: true } }]);
  $.clock.tick(3600_000);
  assert.equal($.ui.notifies.length, 1, 'once');
});

test('a new resets_at replaces the booking; below 90 % cancels it and takes the key back', async () => {
  const at = Date.UTC(2026, 8, 12, 15, 0, 0);
  const { $, dispatch } = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at));
  await turn(dispatch, $);
  $.session.scripted.usage = rl(94, at + 3600_000);
  await turn(dispatch, $);
  $.clock.tick(3 * 3600_000 + 1000);
  assert.deepEqual($.ui.notifies, [], 'the old reset time no longer fires');
  $.clock.tick(3600_000);
  await settle();
  assert.equal($.ui.notifies.length, 1, 'the new one does');
  const second = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at));
  await turn(second.dispatch, second.$);
  second.$.session.scripted.usage = rl(40, at);
  await turn(second.dispatch, second.$);
  assert.deepEqual(second.$.ui.cancels, ['reset-5h']);
  second.$.clock.tick(4 * 3600_000);
  await settle();
  assert.deepEqual(second.$.ui.notifies, []);
});

// plugin/README.md: notifications are sent only while the pane is open. A
// measure arrives whether the pane is open or not (#73); one taken while it
// is closed, or before it was ever opened, books no reset.
test('a measure at 90 % while the pane is closed or never opened books no reset', async () => {
  const at = Date.UTC(2026, 8, 12, 15, 0, 0);
  const never = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at), false);
  await turn(never.dispatch, never.$);
  never.$.clock.tick(4 * 3600_000);
  await settle();
  assert.deepEqual(never.$.ui.notifies, [], 'never opened: nothing');
  const closed = await boot(nowCoach('LATER', 1), NOTIFY, rl(40, at));
  await turn(closed.dispatch, closed.$);
  await closed.dispatch('command.run', { command: 'cctop-pane', args: 'close', origin: { kind: 'composer' } });
  await settle();
  closed.$.session.scripted.usage = rl(93, at);
  await turn(closed.dispatch, closed.$);
  closed.$.clock.tick(4 * 3600_000);
  await settle();
  assert.deepEqual(closed.$.ui.notifies, [], 'closed: nothing');
});

// A reset booked while the pane was open still fires after it is closed
// (plugin/README.md), and a closed pane's measure takes nothing back: one
// below 90 % in the same window cancels nothing.
test('a reset booked while open still fires after close; a closed measure below 90 % cancels nothing', async () => {
  const at = Date.UTC(2026, 8, 12, 15, 0, 0);
  const { $, dispatch } = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at));
  await turn(dispatch, $);
  await dispatch('command.run', { command: 'cctop-pane', args: 'close', origin: { kind: 'composer' } });
  await settle();
  $.session.scripted.usage = rl(40, at);
  await turn(dispatch, $);
  assert.deepEqual($.ui.cancels, [], 'nothing taken back while closed');
  $.clock.tick(4 * 3600_000);
  await settle();
  assert.equal($.ui.notifies.length, 1, JSON.stringify($.ui.notifies));
});

test('a fired reset is forgotten: the new window below 90 % takes nothing back', () => {
  const s = initialNotifyState();
  resetActions(s, [{ key: 'reset-5h', usedPct: 95, resetsAtMs: 5000 }], 0);
  assert.equal(resetFired(s, 'reset-5h'), true);
  assert.deepEqual(resetCancels(s, [{ key: 'reset-5h', usedPct: 2 }]), []);
  s.disabled = true;
  assert.equal(resetFired(s, 'reset-5h'), false, 'nothing is sent after no-channel / disabled');
});

test('the reset notification is not taken back when the next read shows the new window', async () => {
  const at = Date.UTC(2026, 8, 12, 15, 0, 0);
  const { $, dispatch } = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at));
  await turn(dispatch, $);
  $.clock.tick(3 * 3600_000);
  await settle();
  assert.equal($.ui.notifies.length, 1);
  $.session.scripted.usage = rl(2, at + 5 * 3600_000);
  await turn(dispatch, $);
  assert.deepEqual($.ui.cancels, [], 'the notification just delivered stays');
});

test('a booked reset does not fire after a no-channel answer', async () => {
  const at = Date.UTC(2026, 8, 12, 15, 0, 0);
  const { $, dispatch } = await boot(nowCoach('LATER', 1), NOTIFY, rl(93, at));
  await turn(dispatch, $);
  $.ui.notifyAnswer.current = { isSent: false, reason: 'no-channel' };
  $.process.script[`cctop query coach --session ${SESSION} --surface pane`] = ok(JSON.stringify(nowCoach('NOW', 2)));
  $.clock.tick(10_000);
  await settle();
  await settle();
  assert.equal($.ui.notifies.length, 1, 'the nudge asked once and was told no-channel');
  $.clock.tick(3 * 3600_000);
  await settle();
  assert.equal($.ui.notifies.length, 1, 'the reset is not asked');
});

test('a NOW nudge with no fire time is not notified', async () => {
  const c = nowCoach('NOW', 1);
  const { fired_at_ms: _drop, ...bare } = c.nudge;
  const { $ } = await boot({ ...c, nudge: bare }, NOTIFY);
  assert.deepEqual($.ui.notifies, []);
});
