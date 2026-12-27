import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { RenderElement, RenderNode } from 'claude-code';
import { fakeElements, fakeEngine, fakeOn, paneRender, type ProcessScript } from './harness';
import { register } from '../../plugin/hooks/pane';
import { OPTIONAL_VERBS, QUERY_VERBS, initialModel, reduce, unsupportedVerbs, type Action, type Model } from '../../plugin/hooks/model';
import { wantedVerbs } from '../../plugin/hooks/poller';
import { FILLED } from '../../plugin/hooks/views/coach-page';
import { PALETTES } from '../../plugin/hooks/views/overview-charts';
import { MAX_ROWS } from '../../plugin/hooks/views/table';
import { barRows, shared, type Part } from '../../plugin/hooks/views/timeline';
import { renderEvents, type EventsActions } from '../../plugin/hooks/views/events';
import { eventsLayout, eventsPageOf, renderEventsPage, type EventsPage, type EventsPageInput } from '../../plugin/hooks/views/events-page';
import { renderToText } from './render';
import { fixture } from './fixture';

// The Events page (#92): the pages the TUI drew (events-rows.json, written by
// src/ui/events_page.rs beside its snapshots) drawn by the pane, the buttons it
// alone has, and the log behind them.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses);
const WIDTHS = [46, 50, 62, 80, 105, 190];
const NAMES = ['drawing', 'none', 'one', 'same_turn', 'three', 'fifty', 'fifty_open', 'long', 'start', 'waiting', 'b'];
const PUSH = 'Run `git push` again; I will allow it this time.';
const NEXT = 'Next: ask Claude to push again, and allow it this time.';

const TUI = (): Record<string, unknown> => fixture('events-rows');
const page = (name: string): EventsPage => eventsPageOf(TUI()[name])!;
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__events_page__tests__events_page_${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

const quiet = { fill: () => undefined, log: () => undefined };
function draw(p: EventsPage, columns: number, more: Partial<EventsPageInput> = {}): { tree: RenderElement; lines: string[] } {
  presses.clear();
  const tree = renderEventsPage(p, columns, { el, palette: 'dark', actions: quiet, ...more });
  return { tree, lines: renderToText(tree, columns) };
}

type Node = { type: string; props?: Record<string, unknown>; children?: RenderNode[] };
function all(tree: RenderElement, type?: string): Node[] {
  const out: Node[] = [];
  const walk = (node: RenderNode | undefined): void => {
    if (node === undefined || node === null || typeof node === 'string' || node.type === 'engine') return;
    const n = node as Node;
    if (type === undefined || n.type === type) out.push(n);
    for (const c of n.children ?? []) walk(c);
  };
  walk(tree);
  return out;
}
const isButtons = (row: string): boolean => /Put (the prompt )?in the box|\d+ events?\b/.test(row);

test("the page is the TUI's, row for row, at every width of its snapshots", () => {
  assert.deepEqual(Object.keys(TUI()), NAMES);
  for (const name of NAMES) {
    for (const columns of WIDTHS) {
      const p = page(name);
      const want = snapshot(`${name}_${columns}`);
      // Where nothing can be pressed there is no button.
      const plain = draw(p, columns, { actions: undefined });
      const trimmed = (rows: string[]): string[] => rows.join('\n').trimEnd().split('\n');
      assert.deepEqual(trimmed(plain.lines), trimmed(want), `${name} at ${columns}, plain`);
      assert.equal(all(plain.tree, 'Button').length, 0);
      // With them: the same rows, then a blank one, the buttons and the row under them.
      const { lines } = draw(p, columns);
      const l = eventsLayout(p, columns);
      const from = l.form === 'beside' ? 1 + l.t + 3 : 0;
      const part = (rows: string[]): string[] => rows.map((r) => r.slice(from).trimEnd());
      const right = part(lines);
      const at = right.findIndex(isButtons);
      assert.equal(at === -1, p.log === null && p.next === null, `${name} at ${columns}`);
      const words = trimmed(at === -1 ? right : right.slice(0, at));
      assert.deepEqual(words, trimmed(part(want)), `${name} at ${columns}`);
      if (at > 0) assert.equal(right[at - 1], '', `${name} at ${columns}`);
      if (from > 0) assert.deepEqual(lines.map((r) => r.slice(0, from).trimEnd()).slice(0, want.length), want.map((r) => r.slice(0, from).trimEnd()), `${name} at ${columns}, left`);
    }
  }
});

test('the drawing at 62 columns', () => {
  const p = page('drawing');
  const { lines, tree } = draw(p, 62);
  assert.equal(lines.length, 24, lines.join('\n'));
  assert.equal(lines[1], ' Fine until turn 11; one thing is still open: git push');
  assert.equal(lines[2], ' Tool calls in each turn. ██ failed, solved ▚▚ failed, open');
  assert.equal(lines[20], ` ${NEXT}`);
  assert.match(lines[22]!, new RegExp(`Put the prompt in the box.*${p.log![0]}`));
  assert.deepEqual(all(tree, 'Button').map((b) => b.props?.key), ['events-page-do', 'events-page-log']);
  // The open one's line has its colour from the bar to the corner, and it alone.
  const red = all(tree, 'Text').filter((t) => t.props?.color === PALETTES.dark.crit).map((t) => String(t.children?.[0]));
  const lined = red.filter((x) => /[│─╯]/.test(x));
  assert.equal(lined.filter((x) => x === '│').length, 5, JSON.stringify(red));
  assert.match(lined.at(-1)!, /^─+╯$/);
});

const base = (more: Action[] = []): Model => [{ type: 'binary', binary: 'present' } as Action, ...more].reduce(reduce, { ...initialModel(), view: 'events' as const, open: true });
const modelOf = (answer: unknown, events: unknown, more: Action[] = []): Model => base([{ type: 'verbs', verbs: [...QUERY_VERBS], isRoundSupported: true }, { type: 'query', verb: 'events-page', data: answer }, { type: 'query', verb: 'events', data: events }, ...more]);

/** The Events view of a model, with what its presses did. */
function view(model: Model, columns: number): { lines: string[]; tree: RenderElement; did: string[] } {
  const did: string[] = [];
  const actions: EventsActions = { fill: (text) => void did.push(`fill ${text}`), show: (body) => void did.push(`show ${body}`), earlier: () => void did.push('earlier') };
  presses.clear();
  const tree = renderEvents(model, el, columns, { el: el as never, actions });
  return { lines: renderToText(tree, columns), tree, did };
}
const events = (n: number): unknown[] => Array.from({ length: n }, (_, i) => ({ at_ms: 1_767_261_600_000 + i * 1000, kind: 'tool', text: `Bash number ${i + 1}` }));

test('the button fills the box and never sends; no button names a key', () => {
  for (const columns of [30, ...WIDTHS]) {
    const model = modelOf(TUI().drawing, []);
    const { tree, did, lines } = view(model, columns);
    assert.equal(all(tree, 'Button').length, 2, `${columns}`);
    for (const b of all(tree, 'Button')) {
      assert.equal(b.props?.hotkey, undefined);
      assert.doesNotMatch(String(b.props?.label), /^\W*\w\W/);
    }
    presses.get('events-page-do')!();
    assert.deepEqual(did, [`fill ${PUSH}`]);
    // Then the row under it says so, and nothing moves.
    const after = view(reduce(model, { type: 'coach.filled', text: PUSH }), columns).lines;
    assert.equal(after.length, lines.length);
    assert.ok(after.some((l) => l.includes('✓ In your prompt box')), `${columns}`);
    assert.deepEqual(view(reduce(model, { type: 'coach.filled', text: 'something else' }), columns).lines, lines);
  }
});

test('the log is one press away, with earlier events a press each', () => {
  const log = events(306);
  let model = modelOf(TUI().drawing, log);
  const first = view(model, 80);
  presses.get('events-page-log')!();
  assert.deepEqual(first.did, ['show log']);
  model = reduce(model, { type: 'events.body', body: 'log' });
  let shown = view(model, 80);
  assert.match(shown.lines[0]!, /^─── every event ─+ .*0: events.* ───$/);
  assert.match(shown.lines[1]!, /^50 of 256 earlier events +›$/);
  // What the view showed before the page, below them.
  const old = view(base([{ type: 'query', verb: 'events', data: log }]), 80);
  assert.deepEqual(shown.lines.slice(2), old.lines);
  const numbers = (): number => shown.lines.filter((l) => l.includes('Bash number')).length;
  assert.equal(numbers(), 50);
  shown = view(model, 80);
  presses.get('events-earlier')!();
  assert.deepEqual(shown.did, ['earlier']);
  model = reduce(model, { type: 'events.earlier' });
  shown = view(model, 80);
  assert.equal(numbers(), 100);
  assert.match(shown.lines[1]!, /^19 of 206 earlier events +›$/);
  for (let i = 0; i < 3; i++) model = reduce(model, { type: 'events.earlier' });
  shown = view(model, 80);
  assert.equal(numbers(), 119);
  assert.ok(!presses.has('events-earlier'));
  assert.ok(shown.lines.some((l) => l.includes('the newest 119 of 306; cctop run has them all')), shown.lines.slice(0, 5).join('\n'));
  assert.ok(numbers() + 1 <= MAX_ROWS);
  presses.get('events-page-back')!();
  assert.deepEqual(shown.did, ['show page']);
  // Back and in again: the newest fifty.
  model = reduce(reduce(model, { type: 'events.body', body: 'page' }), { type: 'events.body', body: 'log' });
  shown = view(model, 80);
  assert.equal(numbers(), 50);
  // All of them where the frame has the rows.
  for (const [n, presses_] of [[3, 0], [50, 0], [119, 2], [120, 2]] as const) {
    let m = modelOf(TUI().drawing, events(n), [{ type: 'events.body', body: 'log' }]);
    for (let i = 0; i < presses_; i++) m = reduce(m, { type: 'events.earlier' });
    shown = view(m, 80);
    assert.equal(numbers(), n);
    assert.ok(!shown.lines.join('\n').includes('of '), `${n}`);
  }
});

test('nothing open: only the log to press, and always stacked', () => {
  for (const name of ['none', 'same_turn']) {
    const { tree, lines } = draw(page(name), 105);
    assert.deepEqual(all(tree, 'Button').map((b) => b.props?.key), ['events-page-log'], name);
    assert.ok(!lines.join('\n').includes('Next:'), name);
    assert.equal(eventsLayout(page(name), 105).form, 'stacked');
    assert.ok(isButtons(lines.at(-1)!), 'no row kept for a prompt that is not there');
  }
});

test('the empty state: an empty axis, one sentence, nothing to press', () => {
  const { tree, lines } = draw(page('start'), 62);
  assert.deepEqual(lines, ['', ` ${'─'.repeat(60)}`, ' turn 1 has not started yet']);
  assert.equal(all(tree, 'Button').length, 0);
  assert.equal(draw(page('waiting'), 62).lines[2], ' no tool calls yet');
});

test('under 60, stacked, beside from 100: never wider than the pane', () => {
  for (const name of NAMES) {
    for (let columns = 20; columns <= 200; columns++) {
      const { lines } = draw(page(name), columns);
      for (const row of lines) assert.ok([...row].length <= columns, `${name} at ${columns}: ${row}`);
    }
  }
  const form = (name: string, columns: number): string => eventsLayout(page(name), columns).form;
  assert.deepEqual([59, 60, 99, 100].map((c) => form('drawing', c)), ['narrow', 'stacked', 'stacked', 'beside']);
  assert.equal(form('none', 100), 'stacked');
});

test('a short pane gives up blank rows and no words', () => {
  const whole = draw(page('drawing'), 62).lines;
  const words = whole.filter((l) => l !== '');
  for (const height of [whole.length, 21, 10]) {
    const { lines } = draw(page('drawing'), 62, { height });
    assert.deepEqual(lines.filter((l) => l !== ''), words);
    assert.equal(lines.length, Math.max(height, words.length));
  }
});

test("without colours the three parts differ; the colours are the palette's, and red is what is open", () => {
  const text = draw(page('drawing'), 62, { isMono: true }).lines.join('\n');
  for (const part of ['▒▒▒', '▚▚▚', '███', '██ failed, solved ▚▚ failed, open', '✗ git push denied ───', '✓ cargo test passed']) assert.ok(text.includes(part), `${part}\n${text}`);
  for (const palette of ['dark', 'light'] as const) {
    const c = PALETTES[palette];
    const Button = (props: { children?: RenderNode[] }): RenderElement => ({ type: 'Box', props: {}, children: [props.children].flat() }) as unknown as RenderElement;
    const drawn = (name: string) => all(draw(page(name), 62, { palette, el: { ...el, Button } as unknown as EventsPageInput['el'] }).tree, 'Text');
    const colours = (prop: string): unknown[] => [...new Set(drawn('drawing').map((t) => t.props?.[prop]).filter((x) => x !== undefined))].sort();
    assert.deepEqual(colours('color'), [...new Set([c.sand, c.strong, c.crit, c.ok, c.accent, c.fg])].sort());
    for (const bg of colours('backgroundColor')) assert.ok([c.sand, c.strong, c.crit, c.track].includes(bg as string), String(bg));
    const red = (name: string): unknown[] => drawn(name).filter((t) => t.props?.color === c.crit);
    assert.ok(red('drawing').length > 0 && red('one').length > 0);
    for (const name of ['none', 'same_turn', 'start']) assert.deepEqual(red(name), [], name);
  }
});

test('one failed call among many is seen, and the bar keeps its height', () => {
  const text = (turns: Part[][]): string[] => barRows(turns, [], 8, 7, { palette: 'dark', isMono: true }, shared(turns.length, 8)).map((r) => r.map((x) => x.text).join('').slice(0, 3).trim());
  const most: Part[] = [{ value: 400, paint: 'rest' }];
  for (let of = 2; of <= 400; of++) {
    for (const [paint, glyph] of [['solved', '███'], ['open', '▚▚▚']] as const) {
      const bar = text([[{ value: of - 1, paint: 'rest' }, { value: 1, paint }], most]);
      assert.ok(bar.includes(glyph), `1 of ${of}: ${bar.join('|')}`);
      const plain = text([[{ value: of, paint: 'rest' }], most]);
      assert.deepEqual(bar.map((x) => x !== ''), plain.map((x) => x !== ''), `1 of ${of}`);
    }
  }
});

test('what is open is hatched in colours too, in whole cells and in its key', () => {
  for (const other of [1, 7, 8, 13, 59]) {
    const rows = (paint: 'solved' | 'open'): string =>
      barRows([[{ value: 5, paint: 'rest' }, { value: 1, paint }], [{ value: other, paint: 'rest' }]], [], 8, 7, { palette: 'light', isMono: false }, shared(2, 8)).map((r) => r.map((x) => x.text).join('')).join('\n');
    assert.ok(rows('open').includes('▚▚▚') && !rows('solved').includes('▚'), String(other));
  }
  assert.ok(draw(page('drawing'), 62).lines.join('\n').includes('██ failed, solved ▚▚ failed, open'));
});

test('an older cctop keeps its log, and nothing is said of the page', () => {
  const log = events(306);
  const verbs = QUERY_VERBS.filter((v) => !OPTIONAL_VERBS.includes(v));
  const old = base([{ type: 'verbs', verbs, isRoundSupported: true }, { type: 'query', verb: 'events', data: log }]);
  const { lines } = view(old, 80);
  assert.ok(lines[0]!.startsWith('╭8 Events'), lines[0]);
  assert.equal(lines.filter((l) => l.includes('Bash number')).length, 50);
  assert.equal(presses.size, 0, 'no way back to a page that is not there');
  assert.deepEqual(unsupportedVerbs(old), []);
  assert.ok(!wantedVerbs(old).includes('events-page') && wantedVerbs(old).includes('events'));
  assert.ok(wantedVerbs(modelOf({}, [])).includes('events-page'));
  // Swapped for an older one while the pane is open: what the newer one said goes.
  const swapped = reduce(modelOf(TUI().drawing, log), { type: 'verbs', verbs, isRoundSupported: true });
  assert.deepEqual(view(swapped, 80).lines, lines);
  // An answer without a page is none.
  for (const odd of [undefined, null, [], {}, { turns: [1] }, 'x']) assert.equal(eventsPageOf(odd), null);
});

test("the page's row keys are metric ids", () => {
  const ids = new Set([...readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8').matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const keys = new Set(['drawing', 'fifty_open', 'start'].flatMap((name) => all(draw(page(name), 62).tree)).map((n) => n.props?.key).filter((k): k is string => typeof k === 'string' && !k.startsWith('events-')));
  assert.deepEqual([...keys].sort(), ['open_failures', 'tool_calls']);
  for (const k of keys) assert.ok(ids.has(k), k);
});

// -- the pane: what a press does ---------------------------------------------

const SESSION = 'fake-session';
const ok = (stdout: string) => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

test('in the pane: a press fills an empty box, opens the log, and comes back', async () => {
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  for (const verb of QUERY_VERBS) {
    const answer = verb === 'events-page' ? TUI().drawing : verb === 'events' ? events(306) : fixture(verb);
    process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(answer));
  }
  const $ = fakeEngine({ env: { HOME: '/home/user', NO_COLOR: '1' }, process });
  const { on, dispatch } = fakeOn($, { surface: { columns: 160, bodyColumns: 62 } });
  register(on, {});
  const step = async (ms: number): Promise<void> => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await new Promise<void>((resolve) => setTimeout(resolve, 0));
  };
  const text = async (): Promise<string> => renderToText((await dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { bodyColumns: 62 })))!, 62).join('\n');
  const press = async (key: string): Promise<string> => {
    $.ui.press(key);
    await step(1);
    return text();
  };
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  await step(0);
  const open = () => dispatch('command.run', { command: 'cctop-pane', args: 'events', origin: { kind: 'composer' } });
  await open();
  await step(0);
  const first = await text();
  assert.ok(first.includes('one thing is still open: git push') && first.includes('▚▚▚'), first);
  assert.ok((await press('events-page-do')).includes(FILLED));
  assert.deepEqual($.prompt.fills, [PUSH]);
  assert.ok((await press('events-page-log')).includes('0: events'));
  assert.ok((await press('events-earlier')).includes('19 of 206 earlier events'));
  assert.ok((await press('events-page-back')).includes(NEXT));
  // Another view and back, and a new open: the page again.
  for (const again of ['view', 'open']) {
    await press('events-page-log');
    if (again === 'view') {
      await press('files');
      await press('events');
    } else {
      await open();
      await step(1);
    }
    assert.ok((await text()).includes(NEXT), again);
  }
});
