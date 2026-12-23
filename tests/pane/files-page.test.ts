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
import { renderFiles, type FilesRoom } from '../../plugin/hooks/views/files';
import { fileName, filesLayout, filesPageOf, renderFilesPage, type FilesPage, type FilesPageInput } from '../../plugin/hooks/views/files-page';
import { PALETTES } from '../../plugin/hooks/views/overview-charts';
import { MAX_ROWS } from '../../plugin/hooks/views/table';
import { renderToText } from './render';
import { fixture } from './fixture';

// The Files page (#91): the pages the TUI drew (files-rows.json, written by
// src/ui/files_page.rs beside its snapshots) drawn by the pane, the button and
// the presses it alone has, and the table of every file behind them.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses);
const WIDTHS = [46, 50, 62, 80, 105, 190];

const TUI = (): Record<string, unknown> => fixture('files-rows');
const page = (name: string): FilesPage => filesPageOf(TUI()[name])!;
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__files_page__tests__files_page_${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

const quiet = { fill: () => undefined, every: () => undefined };
function draw(p: FilesPage, columns: number, more: Partial<FilesPageInput> = {}): { tree: RenderElement; lines: string[] } {
  presses.clear();
  const tree = renderFilesPage(p, columns, { el, palette: 'dark', actions: quiet, ...more });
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


/** A pane's rows as the TUI has them: the button and the row under it taken out, and the `›`. */
function asTui(lines: string[], p: FilesPage, columns: number): string[] {
  const l = filesLayout(p, columns);
  const bare = (rows: string[]): string[] => {
    const at = rows.findIndex((r) => /^ +\[?.?Put (the prompt )?in the box/.test(r));
    return at < 0 ? rows : [...rows.slice(0, at), ...rows.slice(at + 2)];
  };
  const press = (r: string): string => r.replace(/ *›$/, '');
  if (l.form !== 'beside') return bare(lines).map(press);
  const from = 1 + 2 + l.words + l.gap;
  const left = bare(lines.map((r) => r.slice(0, from).trimEnd()));
  return lines.map((r, i) => press(`${(left[i] ?? '').padEnd(from)}${r.slice(from)}`.trimEnd()));
}

test("the page is the TUI's, row for row, at every width of its snapshots", () => {
  assert.deepEqual(Object.keys(TUI()), ['drawing', 'edits', 'long', 'calm', 'b', 'empty']);
  for (const name of Object.keys(TUI())) {
    for (const columns of WIDTHS) {
      const p = page(name);
      const got = asTui(draw(p, columns).lines, p, columns);
      while (got.at(-1) === '') got.pop();
      assert.deepEqual(got, snapshot(`${name}_${columns}`), `${name} at ${columns}`);
      // Where nothing can be pressed there is no button and no `›`.
      const plain = draw(p, columns, { actions: undefined });
      assert.deepEqual(plain.lines, snapshot(`${name}_${columns}`), `${name} at ${columns}, plain`);
      assert.equal(all(plain.tree, 'Button').length, 0);
    }
  }
});

const base = (more: Action[] = []): Model => [{ type: 'binary', binary: 'present' } as Action, ...more].reduce(reduce, { ...initialModel(), view: 'files' as const, open: true });
const modelOf = (answer: unknown, files: unknown, more: Action[] = []): Model => base([{ type: 'verbs', verbs: [...QUERY_VERBS], isRoundSupported: true }, { type: 'query', verb: 'files-page', data: answer }, { type: 'query', verb: 'files', data: files }, ...more]);

/** The Files view of a model, with what its presses did. */
function view(model: Model, columns: number, height?: number): { lines: string[]; tree: RenderElement; did: string[] } {
  const did: string[] = [];
  const room: FilesRoom = {
    el: el as unknown as FilesRoom['el'],
    actions: { fill: (text) => void did.push(`fill ${text}`), every: () => void did.push('every'), page: () => void did.push('page') },
    ...(height === undefined ? {} : { height }),
  };
  presses.clear();
  const tree = renderFiles(model, el, columns, room);
  return { lines: renderToText(tree, columns), tree, did };
}

const PROMPT = "You already have src/state.rs in context: don't read it whole again. Read only the lines you need, with offset and limit.";

test('the button fills the box and never sends; it names no key', () => {
  for (const columns of [30, ...WIDTHS]) {
    const model = modelOf(TUI().drawing, []);
    const { tree, did, lines } = view(model, columns);
    const button = all(tree, 'Button').filter((b) => b.props?.key === 'files-page-do');
    assert.equal(button.length, 1, `${columns}`);
    assert.equal(button[0]!.props?.label, columns < 46 ? 'Put in the box' : 'Put the prompt in the box');
    assert.equal(button[0]!.props?.hotkey, undefined);
    presses.get('files-page-do')!();
    assert.deepEqual(did, [`fill ${PROMPT}`]);
    assert.ok(!lines.join('\n').includes(FILLED));
    // Then the row under the button says so, and nothing moves.
    const after = view(reduce(model, { type: 'coach.filled', text: PROMPT }), columns);
    assert.equal(after.lines.length, lines.length);
    assert.equal(after.lines.filter((l) => l.includes('✓ In your prompt box')).length, 1, `${columns}`);
    const other = view(reduce(model, { type: 'coach.filled', text: 'something else' }), columns);
    assert.deepEqual(other.lines, lines);
  }
});

test('every file is one press away', () => {
  const files = fixture<{ path: string }[]>('files-b');
  const model = modelOf(fixture('files-page-b'), files);
  for (const columns of WIDTHS) {
    const p = filesPageOf(fixture('files-page-b'))!;
    const counted = view(model, columns);
    const lines = all(counted.tree, 'Button');
    assert.deepEqual(lines.map((b) => b.props?.key), ['files-file_touches-rest', 'files-file_lines-rest', 'files-more']);
    for (const b of lines) {
      const label = String(b.props?.label);
      assert.ok(label.endsWith('›'), label);
      assert.equal([...label].length, filesLayout(p, columns).t, `${columns}: the whole row`);
      presses.get(String(b.props?.key))!();
    }
    assert.deepEqual(counted.did, ['every', 'every', 'every']);
    const every = view(reduce(model, { type: 'files.body', body: 'every' }), columns);
    // The way back, the frame and its header, then a row a file.
    assert.equal(every.lines.length, 1 + 2 + 1 + files.length);
    assert.match(every.lines[0]!, /^─── every file ─+ .*0: files.* ───$/);
    presses.get('files-back')!();
    assert.deepEqual(every.did, ['page']);
  }
  // A page that shows all its files still has the press.
  const few = page('calm');
  assert.ok(all(draw({ ...few, read: { ...few.read!, rest: null }, more: '2 files in all' }, 62).tree, 'Button').some((b) => b.props?.key === 'files-more'));
});

test('a list longer than the view ends with how to see the rest', () => {
  const many = (n: number) => Array.from({ length: n }, (_, i) => ({ path: `/p/f${i}.rs`, reads: 1, edits: 0, writes: 0 }));
  const rows = (n: number): string[] => view(base([{ type: 'query', verb: 'files', data: many(n) }]), 80).lines.slice(1, -1);
  assert.equal(rows(1000).length, MAX_ROWS);
  assert.ok(rows(1000).at(-1)!.includes(`${1000 - (MAX_ROWS - 2)} more files: cctop query files`), rows(1000).at(-1));
  assert.equal(rows(MAX_ROWS - 1).length, MAX_ROWS);
  assert.ok(!rows(MAX_ROWS - 1).join('\n').includes('more files'));
});

test('under 60, stacked, beside from 100: never wider than the pane', () => {
  for (const name of Object.keys(TUI())) {
    for (let columns = 20; columns <= 200; columns++) {
      const { lines } = draw(page(name), columns);
      for (const row of lines) assert.ok([...row].length <= columns, `${name} at ${columns}: ${row}`);
      const height = lines.length + 1;
      if (columns >= 60 && columns < 100) assert.ok(height <= 30, `${name} at ${columns}: ${height} rows`);
    }
  }
  const form = (name: string, columns: number): string => filesLayout(page(name), columns).form;
  assert.deepEqual([59, 60, 99, 100].map((c) => form('drawing', c)), ['narrow', 'stacked', 'stacked', 'beside']);
  assert.equal(form('calm', 100), 'stacked');
});

test('a short pane gives up blank rows and no words', () => {
  const whole = draw(page('drawing'), 62).lines;
  const words = whole.filter((l) => l !== '');
  for (const height of [whole.length, 22, 10]) {
    const { lines } = draw(page('drawing'), 62, { height });
    assert.deepEqual(lines.filter((l) => l !== ''), words);
    assert.equal(lines.length, Math.max(height, words.length));
  }
});

test('nothing stands out: no button, the tables on top; before the first file one sentence', () => {
  const calm = draw(page('calm'), 62);
  assert.ok(calm.lines[1]!.includes('Read most often'), calm.lines.join('\n'));
  assert.ok(!calm.lines.join('\n').includes('◆') && !presses.has('files-page-do'));
  const none = draw(page('empty'), 62);
  assert.deepEqual(none.lines.filter((l) => l !== ''), ['   Claude has not opened a file yet.']);
  assert.equal(all(none.tree, 'Button').length, 0);
});

test('a name is cut in its middle, as the TUI cuts it', () => {
  const names = ['packages/ui/observability.rs', '…/ui/observability.rs', '…/observability.rs'];
  assert.deepEqual([40, 27, 19, 14, 1, 0].map((w) => fileName(names, w)), [names[0], names[1], names[2], '…/ob…bility.rs', '…', '']);
  assert.equal(fileName(['…/ingest/…/handler.rs'], 17), '…/ing…/handler.rs');
});

test("an older cctop keeps its table, and nothing is said of the page", () => {
  const files = fixture('files');
  const verbs = QUERY_VERBS.filter((v) => !OPTIONAL_VERBS.includes(v));
  const old = base([{ type: 'verbs', verbs, isRoundSupported: true }, { type: 'query', verb: 'files', data: files }]);
  const { lines, tree } = view(old, 80);
  assert.ok(lines[0]!.startsWith('╭7 Files ─ 4 touched'), lines[0]);
  assert.equal(all(tree, 'Button').length, 0, 'no way back to a page that is not there');
  assert.deepEqual(unsupportedVerbs(old), []);
  assert.ok(!wantedVerbs(old).includes('files-page') && wantedVerbs(old).includes('files'));
  // Nor is it asked before the binary said what it has: an older engine would answer with an error.
  assert.ok(!wantedVerbs(base()).includes('files-page') && wantedVerbs(base()).includes('files'));
  // Swapped for an older one while the pane is open: what the newer one said goes.
  const swapped = reduce(modelOf(TUI().drawing, files), { type: 'verbs', verbs, isRoundSupported: true });
  assert.deepEqual(view(swapped, 80).lines, lines);
  // An answer without a page is none.
  for (const odd of [undefined, null, [], {}, { tip: {} }, 'x']) assert.equal(filesPageOf(odd), null);
});

test('without colours the rest of a bar is blank; the bars are the palette\'s, one is amber, none is red', () => {
  const mono = draw(page('drawing'), 62, { isMono: true }).lines;
  const bar = (rows: string[], of: string): number => rows.find((l) => l.includes(of))!.split('▆').length - 1;
  assert.deepEqual([bar(mono, '22k in one read'), bar(mono, 'docs/metrics.md')], [11, 6]);
  assert.ok(mono.some((l) => l.startsWith(' ◆ src/state.rs  ')) && mono.some((l) => l.includes('+142  −38')));
  for (const palette of ['dark', 'light'] as const) {
    const c = PALETTES[palette];
    // The buttons drawn with their children.
    const Button = (props: { children?: RenderNode[] }): RenderElement => ({ type: 'Box', props: {}, children: [props.children].flat() }) as unknown as RenderElement;
    const { tree } = draw(page('drawing'), 62, { palette, el: { ...el, Button } as unknown as FilesPageInput['el'] });
    const texts = all(tree, 'Text');
    const colours = new Set(texts.map((t) => t.props?.color).filter((x) => x !== undefined));
    assert.deepEqual([...colours].sort(), [c.warn, c.accent, c.fg, c.dim, c.track].sort());
    const amber = texts.filter((t) => t.props?.color === c.warn && String(t.children?.[0]).includes('▆'));
    assert.equal(amber.length, 1);
  }
});

test("the page's row keys are metric ids", () => {
  const ids = new Set([...readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8').matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const keys = new Set(all(draw(page('drawing'), 62).tree).map((n) => n.props?.key).filter((k): k is string => typeof k === 'string' && !k.startsWith('files-')));
  assert.deepEqual([...keys].sort(), ['coach_rework', 'file_lines', 'file_rereads', 'file_touches']);
  for (const k of keys) assert.ok(ids.has(k), k);
});

// -- the pane: what a press does ---------------------------------------------

const SESSION = 'fake-session';
const ok = (stdout: string) => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

test('in the pane: the press fills an empty box, keeps a draft, opens every file and comes back', async () => {
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  for (const verb of QUERY_VERBS) {
    const answer = verb === 'files-page' ? TUI().drawing : fixture(verb);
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
  await dispatch('command.run', { command: 'cctop-pane', args: 'files', origin: { kind: 'composer' } });
  await step(0);
  const first = await text();
  assert.ok(first.includes('src/state.rs was read 6 times'), first);
  assert.ok(!first.includes('files-page'), first);
  // `NO_COLOR` reached the bars.
  assert.equal(first.split('\n').find((l) => l.includes('docs/metrics.md'))!.split('▆').length - 1, 6);
  $.ui.press('files-page-do');
  await step(1);
  assert.deepEqual($.prompt.fills, [PROMPT]);
  assert.ok((await text()).includes(FILLED));
  $.ui.press('files-file_touches-rest');
  await step(1);
  assert.ok((await text()).includes('0: files'));
  $.ui.press('files-back');
  await step(1);
  assert.ok((await text()).includes('Read most often'));
  // Another view and back, and a new open: the page again.
  for (const again of ['tools', 'files']) {
    $.ui.press('files-file_touches-rest');
    await step(1);
    if (again === 'tools') {
      $.ui.press('tools');
      await step(1);
      await text();
      $.ui.press('files');
    } else await dispatch('command.run', { command: 'cctop-pane', args: 'files', origin: { kind: 'composer' } });
    await step(1);
    assert.ok((await text()).includes('Read most often'), again);
  }
});
