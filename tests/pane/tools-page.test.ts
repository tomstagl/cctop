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
import { barRows, noteRows, scale, type Part } from '../../plugin/hooks/views/timeline';
import { renderTools, type ToolsRoom } from '../../plugin/hooks/views/tools';
import { renderToolsPage, toolsLayout, toolsPageOf, type ToolsPage, type ToolsPageInput } from '../../plugin/hooks/views/tools-page';
import { renderToText } from './render';
import { fixture } from './fixture';

// The Tools page (#89): the pages the TUI drew (tools-rows.json, written by
// src/ui/tools_page.rs beside its snapshots) drawn by the pane, the buttons
// and the presses it alone has, and the table of every tool behind them.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses);
const WIDTHS = [46, 50, 62, 80, 105, 190];

const TUI = (): Record<string, unknown> => fixture('tools-rows');
const page = (name: string): ToolsPage => toolsPageOf(TUI()[name])!;
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__tools_page__tests__tools_page_${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

const quiet = { fill: () => undefined, table: () => undefined };
function draw(p: ToolsPage, columns: number, more: Partial<ToolsPageInput> = {}): { tree: RenderElement; lines: string[] } {
  presses.clear();
  const tree = renderToolsPage(p, columns, { el, palette: 'dark', actions: quiet, ...more });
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

const LABELS = ['Tell Claude to read less', 'Push again', 'Try it again', 'Ask for the fix', 'Ask for another way'];
const label = new RegExp(`\\[?(${LABELS.join('|')})\\]?`);

/** A pane's rows as the TUI has them: without the buttons, the row of its own that one has and the row after that, and the `›`. */
function asTui(rows: string[]): string[] {
  const out: string[] = [];
  for (let i = 0; i < rows.length; i++) {
    const bare = rows[i]!.replace(label, '').trimEnd();
    if (bare !== rows[i] && bare.trim() === '') i += rows[i]!.includes('Tell Claude') ? 1 : 0;
    else out.push(bare.replace(/ *›$/, ''));
  }
  return out;
}

test("the page is the TUI's, row for row, at every width of its snapshots", () => {
  assert.deepEqual(Object.keys(TUI()), ['drawing', 'long', 'calm', 'broken', 'b', 'empty']);
  for (const name of Object.keys(TUI())) {
    for (const columns of WIDTHS) {
      const p = page(name);
      const want = snapshot(`${name}_${columns}`);
      // Where nothing can be pressed there is no button and no `›`.
      const plain = draw(p, columns, { actions: undefined });
      assert.deepEqual(plain.lines, want, `${name} at ${columns}, plain`);
      assert.equal(all(plain.tree, 'Button').length, 0);
      const { lines } = draw(p, columns);
      const l = toolsLayout(p, columns);
      const from = l.form === 'beside' ? 1 + l.t + 3 : 0;
      const cut = (rows: string[]): string[] => rows.map((r) => r.slice(from).trimEnd());
      const got = asTui(cut(lines));
      while (got.at(-1) === '') got.pop();
      const right = cut(want);
      while (right.at(-1) === '') right.pop();
      assert.deepEqual(got, right, `${name} at ${columns}`);
      if (from > 0) assert.deepEqual(lines.map((r) => r.slice(0, from).trimEnd()).slice(0, want.length), want.map((r) => r.slice(0, from).trimEnd()), `${name} at ${columns}, left`);
    }
  }
});

test('the drawing at 62 columns, with its buttons', () => {
  const { lines } = draw(page('drawing'), 62);
  assert.equal(lines.length, 29, lines.join('\n'));
  const at = (text: string): number => lines.findIndex((l) => l.includes(text));
  assert.equal(at('Tell Claude to read less'), at('cargo test      show only') + 2);
  assert.equal(at('git push denied'), at('Tell Claude to read less') + 2);
  assert.match(lines[at('git push denied')]!, /✗ git push denied, in turn 13 {3}\W*Push again/);
  assert.match(lines.at(-1)!, /^ Both tools and their 45 calls +›$/);
});

const base = (more: Action[] = []): Model => [{ type: 'binary', binary: 'present' } as Action, ...more].reduce(reduce, { ...initialModel(), view: 'tools' as const, open: true });
const modelOf = (answer: unknown, tools: unknown, more: Action[] = []): Model => base([{ type: 'verbs', verbs: [...QUERY_VERBS], isRoundSupported: true }, { type: 'query', verb: 'tools-page', data: answer }, { type: 'query', verb: 'tools', data: tools }, ...more]);

/** The Tools view of a model, with what its presses did. */
function view(model: Model, columns: number, height?: number): { lines: string[]; tree: RenderElement; did: string[] } {
  const did: string[] = [];
  const room: ToolsRoom = {
    el: el as unknown as ToolsRoom['el'],
    actions: { fill: (text) => void did.push(`fill ${text}`), table: () => void did.push('table'), page: () => void did.push('page') },
    ...(height === undefined ? {} : { height }),
  };
  presses.clear();
  const tree = renderTools(model, el, columns, 0, room);
  return { lines: renderToText(tree, columns), tree, did };
}

const LESS = page('drawing').advice!.button.text;
const PUSH = 'Run `git push` again; I will allow it this time.';

test('the buttons fill the box and never send; they name no key', () => {
  for (const columns of [30, ...WIDTHS]) {
    const model = modelOf(TUI().drawing, {});
    const { tree, did, lines } = view(model, columns);
    const buttons = all(tree, 'Button').filter((b) => b.props?.key !== 'tools-table');
    assert.deepEqual(buttons.map((b) => b.props?.key), ['tools-page-do', 'tools-page-fix']);
    assert.deepEqual(buttons.map((b) => b.props?.label), ['Tell Claude to read less', 'Push again']);
    for (const b of all(tree, 'Button')) assert.equal(b.props?.hotkey, undefined);
    presses.get('tools-page-do')!();
    presses.get('tools-page-fix')!();
    assert.deepEqual(did, [`fill ${LESS}`, `fill ${PUSH}`]);
    assert.ok(!lines.join('\n').includes(FILLED.slice(0, 20)));
    // Then the row under the pressed one says so, and nothing moves.
    const row = (rows: string[]): number => rows.findIndex((l) => l.includes('✓ In your prompt box'));
    const rows = [LESS, PUSH].map((text) => {
      const after = view(reduce(model, { type: 'coach.filled', text }), columns).lines;
      assert.equal(after.length, lines.length);
      assert.equal(after.filter((l) => l.includes('✓')).length, 1, `${columns}`);
      const i = row(after);
      assert.match(after[i - 1]!, text === LESS ? /Tell Claude/ : /Push again/, `${columns}`);
      return i;
    });
    assert.ok(rows[0]! < rows[1]!, `${columns}`);
    const other = view(reduce(model, { type: 'coach.filled', text: 'something else' }), columns);
    assert.deepEqual(other.lines, lines);
  }
});

test('the table is one press away', () => {
  const tools = fixture<{ tools: { tool: string }[] }>('tools');
  const model = modelOf(fixture('tools-page'), tools);
  for (const columns of WIDTHS) {
    const first = view(model, columns);
    const line = all(first.tree, 'Button').at(-1)!;
    assert.equal(line.props?.key, 'tools-table');
    assert.match(String(line.props?.label), /^All 10 tools and their 257 calls +›$/);
    assert.equal([...String(line.props?.label)].length, toolsLayout(toolsPageOf(fixture('tools-page'))!, columns).words, 'the whole row');
    presses.get('tools-table')!();
    assert.deepEqual(first.did, ['table']);
    const table = view(reduce(model, { type: 'tools.body', body: 'table' }), columns);
    assert.match(table.lines[0]!, /^─── every tool ─+ .*0: tools.* ───$/);
    presses.get('tools-back')!();
    assert.deepEqual(table.did, ['page']);
    // What the view showed before the page, under the way back.
    const old = view(base([{ type: 'query', verb: 'tools', data: tools }]), columns);
    assert.deepEqual(table.lines.slice(1), old.lines);
    const text = table.lines.join('\n');
    assert.ok(text.includes('top ctx') && text.includes('p95'), text);
  }
});

test('under 60, stacked, beside from 100: never wider than the pane', () => {
  for (const name of Object.keys(TUI())) {
    for (let columns = 20; columns <= 200; columns++) {
      const { lines } = draw(page(name), columns);
      for (const row of lines) assert.ok([...row].length <= columns, `${name} at ${columns}: ${row}`);
    }
  }
  const form = (name: string, columns: number): string => toolsLayout(page(name), columns).form;
  assert.deepEqual([59, 60, 99, 100].map((c) => form('drawing', c)), ['narrow', 'stacked', 'stacked', 'beside']);
  assert.equal(form('calm', 100), 'stacked');
  // What is broken and its button: one row where both fit.
  const together = (columns: number): boolean => draw(page('drawing'), columns).lines.some((l) => l.includes('git push denied') && l.includes('Push again'));
  assert.deepEqual([62, 38].map(together), [true, false]);
});

test('a short pane gives up blank rows and no words', () => {
  const whole = draw(page('drawing'), 62).lines;
  const words = whole.filter((l) => l !== '');
  for (const height of [whole.length, 25, 10]) {
    const { lines } = draw(page('drawing'), 62, { height });
    assert.deepEqual(lines.filter((l) => l !== ''), words);
    assert.equal(lines.length, Math.max(height, words.length));
  }
});

test('without large results: no advice and no button of it, the chart stands; before the first call one sentence', () => {
  const calm = draw(page('calm'), 62);
  assert.ok(calm.lines.some((l) => l.includes('███')) && !calm.lines.join('\n').includes('What to do'));
  assert.deepEqual([...presses.keys()], ['tools-table']);
  const none = draw(page('empty'), 62);
  assert.deepEqual(none.lines.filter((l) => l !== ''), [' No tool calls yet.']);
  assert.equal(all(none.tree, 'Button').length, 0);
});

test('an older cctop keeps its table, and nothing is said of the page', () => {
  const tools = fixture('tools');
  const verbs = QUERY_VERBS.filter((v) => !OPTIONAL_VERBS.includes(v));
  const old = base([{ type: 'verbs', verbs, isRoundSupported: true }, { type: 'query', verb: 'tools', data: tools }]);
  const { lines, tree } = view(old, 80);
  assert.ok(lines[0]!.startsWith('╭5 Tools ─ 257 calls'), lines[0]);
  assert.equal(all(tree, 'Button').length, 0, 'no way back to a page that is not there');
  assert.deepEqual(unsupportedVerbs(old), []);
  assert.ok(!wantedVerbs(old).includes('tools-page') && wantedVerbs(old).includes('tools'));
  assert.ok(!wantedVerbs(base()).includes('tools-page') && wantedVerbs(modelOf({}, {})).includes('tools-page'));
  // Swapped for an older one while the pane is open: what the newer one said goes.
  const swapped = reduce(modelOf(TUI().drawing, tools), { type: 'verbs', verbs, isRoundSupported: true });
  assert.deepEqual(view(swapped, 80).lines, lines);
  // An answer without a page is none.
  for (const odd of [undefined, null, [], {}, { turns: [1] }, 'x']) assert.equal(toolsPageOf(odd), null);
});

test('without colours the two parts differ; the colours are the palette\'s, and only what is broken is red', () => {
  const mono = draw(page('drawing'), 62, { isMono: true });
  const text = mono.lines.join('\n');
  for (const part of ['▒▒▒', '███', '██ one large result', '● src/state.rs ───', '✗ git push denied']) assert.ok(text.includes(part), `${part}\n${text}`);
  assert.ok(!draw(page('calm'), 62, { isMono: true }).lines.join('\n').includes('█'));
  for (const palette of ['dark', 'light'] as const) {
    const c = PALETTES[palette];
    const Button = (props: { children?: RenderNode[] }): RenderElement => ({ type: 'Box', props: {}, children: [props.children].flat() }) as unknown as RenderElement;
    const { tree } = draw(page('drawing'), 62, { palette, el: { ...el, Button } as unknown as ToolsPageInput['el'] });
    const texts = all(tree, 'Text');
    const colours = (prop: string): unknown[] => [...new Set(texts.map((t) => t.props?.[prop]).filter((x) => x !== undefined))].sort();
    assert.deepEqual(colours('color'), [c.sand, c.strong, c.accent, c.crit, c.fg].sort());
    assert.deepEqual(colours('backgroundColor'), [c.sand, c.track].sort());
    const red = texts.filter((t) => t.props?.color === c.crit).map((t) => String(t.children?.[0]).trim());
    assert.deepEqual(red, ['✗']);
  }
});

const line = (row: { text: string }[]): string => row.map((s) => s.text).join('').trimEnd();
const look = { palette: 'dark' as const, isMono: false };

test('the timeline knows no page: bars in proportion, the older turns in one grey bar, a line a note', () => {
  const plain = (value: number): Part[] => [{ value, paint: 'rest' }];
  assert.deepEqual(barRows([1_000_000, 500_000, 1, 0].map(plain), [], 60, 6, look).map(line), ['███', '███', '███', '███ ███', '███ ███', '███ ███ ▁▁▁', ' 1   2   3   4']);
  assert.deepEqual([0, 1, 15, 16, 5000].map((n) => scale(n, 60)), [{ slots: 0, older: 0 }, { slots: 1, older: 0 }, { slots: 15, older: 0 }, { slots: 15, older: 2 }, { slots: 15, older: 4986 }]);
  // `‹286` leaves no blank before the next number: a bold one moves a cell (the TUI's test has the same).
  const many = Array.from({ length: 300 }, () => plain(1));
  const axis = (bold: number[]): string => line(barRows(many, bold, 60, 6, look).at(-1)!);
  assert.ok(axis([]).startsWith('‹286    288 '), axis([]));
  assert.ok(axis([287]).startsWith('‹286 287 '), axis([287]));
  const older = barRows([2, 4, 9, 3].map(plain), [], 12, 3, look);
  assert.deepEqual(older.map(line), ['    ███', '    ███', '███ ███ ███', '‹2   3   4']);
  assert.equal(older[2]![0]!.color, PALETTES.dark.dim);
  // Two of them in one turn, a third later.
  const note = (turn: number, name: string) => ({ turn, names: [name], said: ['≈9k in one read', '≈9k'], mark: { glyph: '◐', style: {} } });
  assert.deepEqual(noteRows([note(1, 'one.rs'), note(1, 'two.rs'), note(5, 'three.rs')], scale(5, 40), 40).map(line), [
    ' │               │',
    ' │               ╰ ◐ three.rs',
    ' │                  ≈9k in one read',
    ' ├ ◐ one.rs',
    ' │  ≈9k in one read',
    ' ╰ ◐ two.rs',
    '    ≈9k in one read',
  ]);
});

test("the page's row keys are metric ids", () => {
  const ids = new Set([...readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8').matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const keys = new Set(all(draw(page('drawing'), 62).tree).map((n) => n.props?.key).filter((k): k is string => typeof k === 'string' && !k.startsWith('tools-')));
  assert.deepEqual([...keys].sort(), ['open_failures', 'tokens_to_ctx', 'tool_calls', 'top_ctx']);
  for (const k of keys) assert.ok(ids.has(k), k);
});

// -- the pane: what a press does ---------------------------------------------

const SESSION = 'fake-session';
const ok = (stdout: string) => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

test('in the pane: a press fills an empty box, keeps a draft, opens the table and comes back', async () => {
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  for (const verb of QUERY_VERBS) {
    const answer = verb === 'tools-page' ? TUI().drawing : fixture(verb);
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
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  await step(0);
  const open = () => dispatch('command.run', { command: 'cctop-pane', args: 'tools', origin: { kind: 'composer' } });
  await open();
  await step(0);
  const first = await text();
  assert.ok(first.includes('Three results brought in about 54k'), first);
  assert.ok(!first.includes('tools-page'), first);
  // `NO_COLOR` reached the bars.
  assert.ok(first.includes('▒▒▒'), first);
  $.ui.press('tools-page-fix');
  await step(1);
  assert.deepEqual($.prompt.fills, [PUSH]);
  assert.ok((await text()).includes(FILLED));
  $.ui.press('tools-table');
  await step(1);
  assert.ok((await text()).includes('0: tools'));
  $.ui.press('tools-back');
  await step(1);
  assert.ok((await text()).includes('What to do next time'));
  // Another view and back, and a new open: the page again.
  for (const again of ['view', 'open']) {
    $.ui.press('tools-table');
    await step(1);
    if (again === 'view') {
      $.ui.press('files');
      await step(1);
      await text();
      $.ui.press('tools');
    } else await open();
    await step(1);
    assert.ok((await text()).includes('What to do next time'), again);
  }
});
