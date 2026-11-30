import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { coachOf, type CoachActions } from '../../plugin/hooks/views/coach';
import { bandNudge, bandTree } from '../../plugin/hooks/views/band';
import { fixture } from './fixture';
import { aboveRender, fakeElements, fakeEngine, fakeOn } from './harness';
import { renderToText } from './render';
import { register } from '../../plugin/hooks/pane';

// POC 4's band above the prompt: the nudge in the slot and its two main
// actions, only while there is something to act on and it is not acted on.
const repo = join(__dirname, '..', '..', '..');
const SESSION = 'fake-session';
const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const HELP = `Commands:\n${['summary', 'dashboard', 'coach', 'tools', 'files', 'agents', 'advice', 'events'].map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`;
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const idle = JSON.parse(readFileSync(join(repo, 'tests', 'pane', 'fixtures', 'coach-idle.json'), 'utf8')) as { nudge: Record<string, unknown> };
const FIX = [{ kind: 'prompt', label: 'Draft the fix', payload: 'fix it' }];
const nudge = (cls: string, fired: number, extra: Record<string, unknown> = {}) => ({
  ...idle,
  nudge: { ...idle.nudge, class: cls, id: 'A47', headline: 'Rate limit', fired_at_ms: fired, actions: FIX, acting: false, ...extra },
});
const none = { coachActed: null, coachFilled: null };

const calls: string[][] = [];
const actions: CoachActions = {
  fill: (t) => calls.push(['fill', t]),
  copy: (t, k) => calls.push(['copy', t, k]),
  openSettings: (k) => calls.push(['open', k]),
  snooze: (r) => calls.push(['snooze', r]),
  gotIt: (r) => calls.push(['gotIt', r]),
  agents: () => calls.push(['agents']),
  light: () => {},
  next: () => {},
  act: () => {},
};
const presses = new Map<string, () => void>();
const el = fakeElements(presses);
const line = (cls: string, columns: number, working: boolean, extra: Record<string, unknown> = {}) => {
  const n = bandNudge(coachOf(nudge(cls, 7, extra)), none);
  assert.ok(n !== null);
  const rows = renderToText(bandTree(n, columns, working, el, actions), columns);
  assert.equal(rows.length, 1, rows.join('\n'));
  return rows[0] ?? '';
};

test('the band draws NOW with its headline and two numbered buttons', () => {
  presses.clear();
  const row = line('NOW', 100, false);
  for (const part of ['NOW', 'Rate limit', '1: Draft the fix', '2: Snooze']) assert.ok(row.includes(part), `${part} in ${row}`);
  assert.deepEqual([...presses.keys()], ['coach-band-7-0-fill', 'coach-band-7-snooze']);
  calls.length = 0;
  presses.get('coach-band-7-0-fill')?.();
  presses.get('coach-band-7-snooze')?.();
  assert.deepEqual(calls, [['fill', 'fix it'], ['snooze', 'A47']]);
});

test('the Esc hint only for NOW while working', () => {
  assert.ok(line('NOW', 120, true).includes('Esc stops the turn'));
  assert.ok(!line('NEXT', 120, true).includes('Esc'));
  assert.ok(!line('NOW', 120, false).includes('Esc'));
  assert.ok(line('NEXT', 120, false).includes('NEXT'));
});

test('nothing to act on: no nudge, LATER, acting', () => {
  assert.equal(bandNudge(coachOf({ ...idle, nudge: null }), none), null);
  assert.equal(bandNudge(coachOf(nudge('LATER', 7)), none), null);
  assert.equal(bandNudge(coachOf(nudge('NOW', 7, { acting: true })), none), null);
  assert.equal(bandNudge(null, none), null);
});

test('acted on: pressed or filled', () => {
  const c = coachOf(nudge('NOW', 7));
  assert.equal(bandNudge(c, { coachActed: 'A47:7', coachFilled: null }), null);
  assert.equal(bandNudge(c, { coachActed: 'A47:6', coachFilled: null })?.id, 'A47');
  assert.equal(bandNudge(c, { coachActed: null, coachFilled: 'fix it' }), null);
  assert.equal(bandNudge(c, { coachActed: null, coachFilled: 'something else' })?.id, 'A47');
});

test('narrow: the hint goes first, then the headline is cut', () => {
  const long = { headline: 'Rate limit is close: three fails in a row on gh pr view and git push' };
  const at60 = line('NOW', 60, true, long);
  assert.ok(!at60.includes('Esc'), at60);
  assert.ok([...at60.trimEnd()].length <= 60, at60);
  assert.ok(at60.includes('1: Draft the fix') && at60.includes('2: Snooze'), at60);
  assert.ok(at60.includes('…'), at60);
  const at40 = line('NOW', 40, true, long);
  assert.ok([...at40.trimEnd()].length <= 40, at40);
  assert.ok(at40.includes('Rate lim'), at40);
});

async function boot(coach: unknown) {
  const script: Record<string, ProcessRunResult> = {
    'cctop --version': ok('cctop 0.10.0\n'),
    'cctop query --help': ok(HELP),
    [`cctop query coach --session ${SESSION} --surface pane`]: ok(JSON.stringify(coach)),
  };
  for (const verb of ['summary', 'dashboard', 'tools', 'files', 'agents', 'advice', 'events'] as const) script[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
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
  const set = (data: unknown) => {
    $.process.script[`cctop query coach --session ${SESSION} --surface pane`] = ok(JSON.stringify(data));
  };
  const poll = async () => {
    $.clock.tick(15_000);
    await settle();
    await settle();
  };
  const band = (extra: { hasSurvey?: boolean } = {}) => dispatch<RenderElement | string>('ui.render', aboveRender(100, extra), () => 'core');
  return { $, pane, set, poll, band };
}

const drawn = (tree: RenderElement | string): string => (typeof tree === 'string' ? tree : renderToText(tree, 100).join('\n'));

test('the band draws in mini and not with the Pane drawn', async () => {
  const { pane, band } = await boot(nudge('NOW', 5));
  assert.equal(await band(), 'core', 'off');
  await pane('mini');
  assert.ok(drawn(await band()).includes('Rate limit'));
  await pane('coach');
  assert.equal(await band(), 'core', 'the Pane is drawn');
  await pane('close');
  assert.equal(await band(), 'core', 'off again');
});

test('the band yields to a survey', async () => {
  const { pane, band } = await boot(nudge('NOW', 5));
  await pane('mini');
  assert.equal(await band({ hasSurvey: true }), 'core');
});

test('a press hides the band until a different nudge takes the slot', async () => {
  const { $, pane, band, set, poll } = await boot(nudge('NOW', 5));
  // The snooze takes, and answers a coach still holding A47's fire: the band goes for having acted on it.
  $.process.script[`cctop query coach --snooze A47 --session ${SESSION} --surface pane`] = ok(JSON.stringify(nudge('NOW', 5)));
  await pane('mini');
  const tree = await band();
  assert.ok(drawn(tree).includes('Rate limit'));
  $.ui.press('coach-band-5-snooze');
  await settle();
  await settle();
  assert.equal(await band(), 'core', 'acted on');
  set(nudge('NOW', 6));
  await poll();
  assert.ok(drawn(await band()).includes('Rate limit'), 'a new fire shows again');
});

test('acting on the Up next item does not hide the band for the slot\'s nudge', async () => {
  const { $, pane, band } = await boot(nudge('NOW', 5));
  // The snooze answers the same coach: A47 still holds the slot.
  $.process.script[`cctop query coach --snooze A17 --session ${SESSION} --surface pane`] = ok(JSON.stringify(nudge('NOW', 5)));
  await pane('coach');
  $.ui.press('coach-next-A17-0');
  // The redraw is throttled: the trailing one lands a second later.
  $.clock.tick(1000);
  await settle();
  await settle();
  assert.ok($.ui.presses.has('coach-next-A17-snooze'), [...$.ui.presses.keys()].filter((k) => k.includes('next')).join(' '));
  $.ui.press('coach-next-A17-snooze');
  await settle();
  await settle();
  await pane('mini');
  assert.ok(drawn(await band()).includes('Rate limit'), 'A47 was not acted on');
});

test('a fill the prompt box refused leaves the band up; one that took hides it', async () => {
  const { $, pane, band } = await boot(nudge('NOW', 5));
  await pane('mini');
  await band();
  $.prompt.draft = 'my own words';
  $.ui.press('coach-band-5-0-fill');
  await settle();
  await settle();
  assert.ok(drawn(await band()).includes('Rate limit'), 'the draft was kept: nothing was acted on');
  $.prompt.draft = '';
  $.ui.press('coach-band-5-0-fill');
  await settle();
  await settle();
  assert.equal(await band(), 'core');
});
