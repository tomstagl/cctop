import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { EngineInterface, On, RenderNode } from 'claude-code';
import { fakeEngine, fakeOn, hostReload, imageBytes, paneRender, textOf } from './harness';
import type { Children, Piece } from '../../plugin/hooks/engine';
import { toBase64 } from '../../plugin/hooks/charts';

test('clock: every/after fire on tick in due order and cancel; now resolves the time of the call', async () => {
  const $ = fakeEngine({ now: 1000 });
  const fired: string[] = [];
  // `now` is a Promise (2.1.271+), read at the moment the timer fires.
  const stamp = (label: string) => void $.clock.now().then((at) => fired.push(`${label}@${at}`));
  const every = $.clock.every(1000, () => stamp('every'));
  $.clock.after(1500, () => stamp('after'));
  $.clock.tick(2500);
  assert.deepEqual(fired, [], 'the readings land after the tick, not inside it');
  await Promise.resolve();
  assert.deepEqual(fired, ['every@2000', 'after@2500', 'every@3000']);
  assert.equal(await $.clock.now(), 3500);
  assert.equal($.clock.pending(), 1);
  every.cancel();
  $.clock.tick(5000);
  await Promise.resolve();
  assert.equal(fired.length, 3);
  assert.equal($.clock.pending(), 0);
});

test('fake children: pieces in order, read waits, close ends reads', async () => {
  // Without `children` in the options there is no `open` (2.1.332, and every older test).
  assert.equal((fakeEngine().process as unknown as { open?: unknown }).open, undefined);
  const $ = fakeEngine({ children: (argv) => (argv[1] === 'nope' ? new Error('spawn failed') : 'accept') });
  const p = $.process as unknown as Children;
  await assert.rejects(p.open({ argv: ['cctop', 'nope'] }), /spawn failed/);
  const { token } = await p.open({ argv: ['cctop', 'serve'] });
  const child = $.children?.opened[0];
  assert.ok(child);
  assert.deepEqual(child.argv, ['cctop', 'serve']);
  child.out('a');
  child.err('b');
  child.exit(0);
  const read = (): Promise<Piece> => p.read({ token });
  assert.deepEqual(await read(), { stream: 'stdout', text: 'a' });
  assert.deepEqual(await read(), { stream: 'stderr', text: 'b' });
  assert.deepEqual(await read(), { exit: { code: 0, signal: null } });
  // A read before any piece waits for it.
  const second = await p.open({ argv: ['cctop', 'serve'] });
  const other = $.children?.opened[1];
  assert.ok(other);
  let got: Piece | null = null;
  const waiting = p.read({ token: second.token }).then((piece) => (got = piece));
  await Promise.resolve();
  assert.equal(got, null);
  other.out('late');
  await waiting;
  assert.deepEqual(got, { stream: 'stdout', text: 'late' });
  await p.send({ token: second.token, text: 'ping\n' });
  assert.deepEqual(other.sent, ['ping\n']);
  // After close a waiting read and any later one reject.
  const pending = p.read({ token: second.token });
  await p.close({ token: second.token });
  assert.equal(other.closed, true);
  await assert.rejects(pending, /closed/);
  await assert.rejects(p.read({ token: second.token }), /closed/);
  await assert.rejects(p.send({ token: second.token, text: 'x' }), /closed/);
  // A host reload ends every open child: its exit is queued.
  const third = await p.open({ argv: ['cctop', 'serve'] });
  hostReload($);
  assert.equal($.children?.opened[2]?.closed, true);
  await assert.rejects(p.read({ token: third.token }), /closed/);
});

test('process.run answers from the scripted map and rejects otherwise', async () => {
  const $ = fakeEngine({
    process: {
      'cctop --version': { exitCode: 0, stdout: 'cctop 0.1.1\n', stderr: '', isStdoutTruncated: false, isStderrTruncated: false },
      'cctop boom': new Error('spawn failed'),
    },
  });
  assert.equal((await $.process.run(['cctop', '--version'])).stdout, 'cctop 0.1.1\n');
  await assert.rejects($.process.run(['cctop', 'boom']));
  await assert.rejects($.process.run(['cctop', 'query', 'summary']));
  assert.deepEqual($.process.calls, [['cctop', '--version'], ['cctop', 'boom'], ['cctop', 'query', 'summary']]);
});

test('store, fs, env, session and ui capture', async () => {
  const $ = fakeEngine({ env: { HOME: '/home/user' }, session: { id: 'abc', turns: 3 } });
  await $.store.set('pane', { open: true, view: 'tools' });
  assert.deepEqual(await $.store.get('pane'), { open: true, view: 'tools' });
  assert.deepEqual($.store.map.get('pane'), { open: true, view: 'tools' });
  await $.fs.write('/home/user/.cctop/pane/abc.json', '{}');
  assert.equal(await $.fs.exists('/home/user/.cctop/pane/abc.json'), true);
  assert.equal($.fs.files.size, 1);
  assert.equal(await $.env.get('HOME'), '/home/user');
  assert.equal(await $.session.id(), 'abc');
  assert.equal(await $.session.turns(), 3);
  $.ui.invalidate('ui.render');
  $.ui.invalidate('ui.render');
  $.ui.log('hello');
  assert.equal($.ui.invalidates['ui.render'], 2);
  assert.deepEqual($.ui.logs, ['hello']);
});

test('ui.render: a tree with more Image bytes than Claude Code takes is refused whole, and the catch answers', async () => {
  const LIMIT = 2097152;
  const $ = fakeEngine();
  const { Image } = $.ui.resolve({ surface: 'terminal', component: 'Pane' });
  const { on, dispatch } = fakeOn($);
  let half = LIMIT / 2;
  let caught = '';
  on('ui.render', async () => {
    const png = toBase64(new Uint8Array(half));
    return (
      <>
        <Image source={{ png }} columns={1} rows={1} alt="one" />
        <Image source={{ png }} columns={1} rows={1} alt="two" />
      </>
    );
  }).catch(async (_$, _e, next) => {
    caught = next.error.message ?? '';
    return undefined;
  });
  const render = () => dispatch<RenderNode | undefined>('ui.render', paneRender('cctop', 80));
  assert.equal(imageBytes(await render()), LIMIT, 'exactly the limit is taken');
  assert.equal(caught, '');
  half += 1;
  assert.equal(await render(), undefined);
  assert.ok(caught.includes('more than 2097152 bytes of Image source in one tree'), caught);
});

test('elements are tagged factories usable through h', () => {
  const $ = fakeEngine();
  const { Box, Text, Button } = $.ui.resolve({ surface: 'terminal', component: 'Pane' });
  let pressed = 0;
  const tree = (
    <Box flexDirection="row">
      <Text wrap="truncate">hi {1}</Text>
      {false}
      <Button hotkey="1" onPress={() => pressed++}>
        Overview
      </Button>
    </Box>
  );
  assert.ok(tree.type === 'Box');
  assert.deepEqual(tree.props, { flexDirection: 'row' });
  const [t, b] = tree.children ?? [];
  assert.equal(textOf(t), 'hi 1');
  assert.equal(typeof b === 'object' && b.type === 'Button' && b.props.label, 'Overview');
  $.ui.press('Overview');
  assert.equal(pressed, 1);
});

test('fakeOn records registrations and dispatches a chain with next and core', async () => {
  const { on, dispatch, registrations } = fakeOn();
  const trail: string[] = [];
  const loose = on as unknown as (event: string, ...rest: unknown[]) => { catch: (h: unknown) => void };
  loose('tool.call', { tool: 'Bash' }, async (_$: EngineInterface, e: { tool: string }, next: (e: unknown) => Promise<unknown>) => {
    trail.push('outer');
    const r = await next(e);
    trail.push('outer-after');
    return r;
  });
  loose('tool.*', async (_$: EngineInterface, e: unknown, next: (e: unknown) => Promise<unknown>) => {
    trail.push('inner');
    return next(e);
  });
  loose('turn.start', async () => trail.push('never'));
  assert.equal(registrations.length, 3);
  const result = await dispatch('tool.call', { tool: 'Bash' }, () => 'core');
  assert.equal(result, 'core');
  assert.deepEqual(trail, ['outer', 'inner', 'outer-after']);
  trail.length = 0;
  await dispatch('tool.call', { tool: 'Read' });
  assert.deepEqual(trail, ['inner']);
});

test('fakeOn runs the .catch handler when a hook throws', async () => {
  const { on, dispatch, $ } = fakeOn();
  const typed: On = on;
  typed('session.start', () => {
    throw new Error('kaput');
  }).catch(($, e, next) => {
    $.ui.log(`caught ${next.error.message ?? next.error.kind}`);
    return next(e);
  });
  const result = await dispatch('session.start', { cwd: '/x', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/x' }));
  assert.deepEqual(result, { cwd: '/x' });
  assert.deepEqual($.ui.logs, ['caught kaput']);
});

test('fakeOn: a glob hook reads next.event, and a hook on an event name this Claude Code lacks is refused', async () => {
  const { on, dispatch } = fakeOn(fakeEngine(), { unknown: ['session.state'] });
  const heard: string[] = [];
  on('session.*', ($, e, next) => {
    heard.push(next.event);
    return next(e);
  });
  await dispatch('session.compact', {});
  assert.deepEqual(heard, ['session.compact']);
  assert.throws(() => on('session.state', ($, e, next) => next(e)));
});
