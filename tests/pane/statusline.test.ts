import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult } from 'claude-code';
import { statusRow, withStatusRow } from '../../plugin/hooks/views/statusline';
import { QUERY_FIXTURES, fixture } from './fixture';
import { fakeEngine, fakeOn, statusRender } from './harness';
import { register } from '../../plugin/hooks/pane';

// POC 4's status row: one short dim row under the person's own status
// line, only when the 5h window fills before its reset or the cache has
// gone cold or is about to. The person's line itself is never changed.
type Summary = { limits?: unknown; cache: Record<string, { value: unknown }> };
const summary = (o: { exhaustion?: number | null; warm?: boolean; expires?: number; recache?: number } = {}): Summary => {
  const s = JSON.parse(JSON.stringify(fixture('summary'))) as Summary;
  s.limits = { five_hour: { value: 62, unit: '%' }, exhaustion_ms: o.exhaustion ?? null };
  if (o.warm !== undefined) s.cache.warm!.value = o.warm;
  if (o.expires !== undefined) s.cache.expires_in!.value = o.expires;
  if (o.recache !== undefined) s.cache.recache_tokens_if_cold!.value = o.recache;
  return s;
};
const DIM = '\x1b[2m';
const UNDIM = '\x1b[22m';

test('statusRow: only what needs attention', () => {
  assert.equal(statusRow(summary({ exhaustion: 6_600_000, expires: 59 * 60_000 })), 'cctop  5h full in 1h50');
  assert.equal(statusRow(summary({ warm: false, recache: 158_000 })), 'cctop  cache cold, next turn re-writes 158k');
  assert.equal(statusRow(summary({ expires: 180_000 })), 'cctop  cache 3m left');
  assert.equal(statusRow(summary({ exhaustion: 6_600_000, expires: 180_000 })), 'cctop  5h full in 1h50 · cache 3m left');
  assert.equal(statusRow(fixture('summary')), null, 'warm, 50 min left, no exhaustion');
  assert.equal(statusRow(undefined), null);
});

test('withStatusRow: appended under the person\'s line, never pushing it out', () => {
  assert.equal(withStatusRow('mine', 'cctop  x', 5), `mine\n${DIM}cctop  x${UNDIM}`);
  assert.equal(withStatusRow(null, 'cctop  x', 5), `${DIM}cctop  x${UNDIM}`);
  assert.equal(withStatusRow('', 'cctop  x', 5), `${DIM}cctop  x${UNDIM}`);
  assert.equal(withStatusRow('a\nb', 'cctop  x', 2), null);
  assert.equal(withStatusRow('mine', 'cctop  x', 0), null);
  assert.equal(withStatusRow(null, 'cctop  x', 0), null);
});

const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

async function boot(s: unknown) {
  const SESSION = 'fake-session';
  const script: Record<string, ProcessRunResult> = { 'cctop --version': ok('cctop 0.10.0\n') };
  for (const verb of QUERY_FIXTURES) script[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  script[`cctop query summary --session ${SESSION} --surface pane`] = ok(JSON.stringify(s));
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
  const line = () => dispatch<string | null>('ui.render', statusRender('mine'), (e: { props: { text: string | null } }) => e.props.text);
  return { pane, line };
}

test('the row is appended only in mini or behind /diff, and only with something to say', async () => {
  const { pane, line } = await boot(summary({ exhaustion: 6_600_000 }));
  assert.equal(await line(), 'mine', 'off');
  await pane('mini');
  assert.equal(await line(), `mine\n${DIM}cctop  5h full in 1h50${UNDIM}`);
  await pane('coach');
  assert.equal(await line(), 'mine', 'the Pane is drawn');
  await pane('close');
  assert.equal(await line(), 'mine', 'off again');
});

test('nothing to say: the person\'s line passes unchanged', async () => {
  const { pane, line } = await boot(fixture('summary'));
  await pane('mini');
  assert.equal(await line(), 'mine');
});
