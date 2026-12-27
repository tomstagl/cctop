import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import type { RenderElement, RenderNode } from 'claude-code';
import { fakeElements } from './harness';
import { drawPicture, imagePlan, instantiateCharts, type ChartRenderer, type ChartsMode, type Drawn, type Picture } from '../../plugin/hooks/charts';
import { initialModel, reduce, screenOf, type Action, type Model } from '../../plugin/hooks/model';
import { renderCoach, type CoachActions } from '../../plugin/hooks/views/coach';
import { buttonRows } from '../../plugin/hooks/views/band';
import { FILLED, MORE, coachJobs, coachLayout, coachPageOf, renderCoachPage, type CoachPage, type CoachPageInput } from '../../plugin/hooks/views/coach-page';
import { PALETTES, type ChartElements, type Pictures } from '../../plugin/hooks/views/overview-charts';
import { renderToText } from './render';
import { fixture } from './fixture';
import type { Pin } from './pane-boxes.test';

// The Coach page (#88): the pages the TUI drew (coach-page-rows.json, written
// by src/ui/coach_page.rs beside its snapshots) drawn by the pane, the buttons
// it alone has, and what a press does.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses) as unknown as ChartElements;
const WIDTHS = [46, 50, 62, 80, 105, 190];
const NOW = Date.UTC(2026, 8, 12, 12, 0, 0);

let rendererP: Promise<ChartRenderer> | null = null;
function renderer(): Promise<ChartRenderer> {
  rendererP ??= (async () => {
    const bytes = readFileSync(join(repo, 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return instantiateCharts(await wa.compile(bytes));
  })();
  return rendererP;
}

async function picturesOf(p: CoachPage, columns: number, mode: ChartsMode = 'cells'): Promise<Pictures> {
  const wasm = await renderer();
  const jobs = coachJobs(p, columns);
  const plan = imagePlan(jobs, mode);
  const out = new Map<string, Picture>();
  for (const job of jobs) {
    const pic = drawPicture(wasm, job, plan.has(job.key) ? 'image' : 'cells');
    if (pic !== null) out.set(job.key, pic);
  }
  return { get: (k) => out.get(k) };
}

const quiet = { press: () => undefined, fill: () => undefined, snooze: () => undefined, why: () => undefined };
async function draw(p: CoachPage, columns: number, more: Partial<CoachPageInput> = {}, mode?: ChartsMode): Promise<{ tree: RenderElement; lines: string[] }> {
  presses.clear();
  const tree = renderCoachPage(p, columns, { el, pictures: await picturesOf(p, columns, mode), actions: quiet, ...more });
  return { tree, lines: renderToText(tree, columns) };
}

const TUI = (): Record<string, unknown> => fixture('coach-page-rows');
const tuiPage = (name: string): CoachPage => coachPageOf({ page: TUI()[`coach_page_${name}`] })!;
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__coach_page__tests__${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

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
const keys = (tree: RenderElement): string[] => all(tree).map((n) => String(n.props?.key));

const coaches = (): string[] => readdirSync(join(repo, 'tests', 'pane', 'fixtures')).filter((f) => /^coach.*\.json$/.test(f) && f !== 'coach-page-rows.json').map((f) => f.replace('.json', ''));

/** A pane's rows as the TUI has them: its buttons and the line under them taken out, and the `›`. */
function asTui(lines: string[], columns: number): string[] {
  const rows = lines.map((l) => l.replace(/ *›$/, ''));
  const isButtons = (l: string): boolean => /(Why\?|Limits and later tips)$/.test(l);
  if (columns >= 100) {
    // Beside the chart: only the words of that row.
    const from = 1 + coachLayout(columns, false).left;
    return rows.map((l) => (isButtons(l) ? l.slice(0, from).trimEnd() : l));
  }
  const at = rows.findIndex(isButtons);
  assert.ok(at > 0, 'the buttons are there');
  rows.splice(at, columns < 60 ? 1 : 2);
  return rows;
}

test('the page is the TUI\'s, row for row, at every width of its snapshots', async () => {
  const names = Object.keys(TUI());
  assert.equal(names.length, 7 * WIDTHS.length);
  for (const name of names) {
    const columns = Number(name.split('_').at(-1));
    const { lines } = await draw(tuiPage(name.replace('coach_page_', '')), columns);
    const got = asTui(lines, columns);
    while (got.at(-1) === '') got.pop();
    assert.deepEqual(got, snapshot(name), name);
  }
});

function modelOf(coach: unknown, more: Action[] = []): Model {
  const actions: Action[] = [{ type: 'binary', binary: 'present' }, { type: 'query', verb: 'coach', data: coach }, ...more];
  return actions.reduce(reduce, { ...initialModel(), view: 'coach' as const, open: true });
}

/** The Coach view of a model, with what its presses did. */
async function view(model: Model, columns: number, height?: number): Promise<{ lines: string[]; tree: RenderElement; did: string[] }> {
  const did: string[] = [];
  const note = (what: string) => (...args: unknown[]) => void did.push([what, ...args].join(' '));
  const names = ['fill', 'copy', 'openSettings', 'snooze', 'gotIt', 'agents', 'light', 'next', 'act', 'body'] as const;
  const actions = Object.fromEntries(names.map((n) => [n, note(n)])) as unknown as CoachActions;
  const p = coachPageOf(model.query.coach);
  presses.clear();
  const charts = p === null ? undefined : { el, pictures: await picturesOf(p, columns) };
  const tree = renderCoach(model, el, columns, actions, NOW, { ...(charts ? { charts } : {}), ...(height === undefined ? {} : { height }) });
  return { lines: renderToText(tree, columns), tree, did };
}

test('tip, reason and button stand within the first 27 rows at 62 columns, all of it within 30', async () => {
  for (const name of coaches()) {
    const model = modelOf(fixture(name));
    const { lines } = await view(model, 62);
    // The bar of the views is one row more.
    const button = 1 + 1 + lines.findIndex((l) => l.endsWith('Why?') || l.includes(MORE));
    assert.ok(button > 1 && button <= 27, `${name}: the buttons on row ${button}`);
    assert.ok(1 + lines.length <= 30, `${name}: ${lines.length} rows`);
  }
});

test('a short pane gives up blank rows, then the band\'s edges, and no words', async () => {
  const page = tuiPage('fresh_62');
  const whole = (await draw(page, 62)).lines;
  const words = whole.filter((l) => l !== '' && !/^ [▄▀]+$/.test(l));
  assert.equal(whole.length, 28);
  for (const height of [28, 25, 22, 10]) {
    const { lines } = await draw(page, 62, { height });
    assert.deepEqual(lines.filter((l) => l !== '' && !/^ [▄▀]+$/.test(l)), words, `${height}`);
    assert.ok(lines.length <= Math.max(height, words.length + 0), `${height}: ${lines.length}`);
  }
});

test('the Tests row is a button only while edits are untested', async () => {
  // The command is the session's own; without one it is the project's tests.
  const page = tuiPage('fresh_62');
  assert.equal(page.tests.press, 'Run `cargo test` and fix what fails.');
  assert.equal(coachPageOf(fixture('coach-b'))!.tests.press, null, 'only documents were edited');
  assert.equal(coachPageOf(fixture('coach-r353'))!.tests.press, "Run this project's tests and fix what fails.");
  for (const columns of WIDTHS) {
    const model = modelOf({ ...fixture<object>('coach'), page: TUI()[`coach_page_fresh_${columns}`] });
    const { tree, lines, did } = await view(model, columns);
    const row = all(tree, 'Button').filter((b) => b.props?.key === 'coach-page-tests');
    assert.equal(row.length, 1, `${columns}`);
    const text = String(row[0]!.props?.label);
    assert.ok(text.startsWith('Tests') && text.endsWith('›'), text);
    assert.equal([...text].length, coachLayout(columns, page.after !== null).left, `${columns}: the whole row`);
    assert.ok(lines.some((l) => l.includes('›')), `${columns}`);
    presses.get('coach-page-tests')!();
    assert.deepEqual(did, [`fill ${page.tests.press}`]);
  }
  const tested = { ...page, tests: { ...page.tests, press: null } };
  const { tree, lines } = await draw(tested, 62);
  assert.ok(!keys(tree).includes('coach-page-tests') && !lines.join('\n').includes('›'));
  assert.ok(lines.at(-1)!.includes(' ago'), 'the age stays');
});

test('the first button fills and never sends; the buttons name no key', async () => {
  const hands = 'Write a short hand-off note to HANDOFF.md: goal, decisions, open items, next step.';
  const model = modelOf({ ...fixture<object>('coach'), page: TUI().coach_page_fresh_62 });
  const { tree, did, lines } = await view(model, 62);
  const buttons = all(tree, 'Button').filter((b) => /^coach-page-(do|snooze|why)$/.test(String(b.props?.key)));
  assert.deepEqual(buttons.map((b) => [b.props?.key, b.props?.label]), [['coach-page-do', 'Put the prompt in the box'], ['coach-page-snooze', 'Snooze'], ['coach-page-why', 'Why?']]);
  for (const b of buttons) assert.equal(b.props?.hotkey, undefined);
  for (const k of ['do', 'snooze', 'why']) presses.get(`coach-page-${k}`)!();
  assert.deepEqual(did, [`fill ${hands}`, 'snooze A23', 'body why']);
  assert.ok(!lines.join('\n').includes(FILLED));
  // Then the line under the buttons says so, for the tip's text and the tests'.
  const said = [hands, coachPageOf(model.query.coach)!.tests.press!];
  for (const text of said) {
    const after = await view(reduce(model, { type: 'coach.filled', text }), 62);
    assert.equal(after.lines.length, lines.length);
    assert.equal(after.lines.filter((l) => l.trim() === FILLED).length, 1);
  }
  const other = await view(reduce(model, { type: 'coach.filled', text: 'something else' }), 62);
  assert.ok(!other.lines.join('\n').includes(FILLED));
});

test('a button is its label on a ground of its own, no letter that looks like a key', () => {
  for (const palette of ['dark', 'light'] as const) {
    const drawn: Node[] = [];
    const Button = (props: { children?: Node[] }): RenderElement => {
      drawn.push(...(props.children ?? []));
      return el.Box({});
    };
    const long = 'Put the prompt in the box';
    const press = (): void => undefined;
    const rows = (w: number): number => buttonRows([{ id: 'do', label: long, short: 'Short', press }, { id: 'why', label: 'Why?', press }], w, palette, { ...el, Button } as unknown as typeof el, 'x').length;
    // Both labels with a cell on each side, and two between them.
    assert.equal(rows(long.length + 2 + 2 + 6), 1);
    const { fg, track } = PALETTES[palette];
    assert.deepEqual(drawn.map((t) => [t.children, t.props?.color, t.props?.backgroundColor]), [[[` ${long} `], fg, track], [[' Why? '], fg, track]]);
    drawn.length = 0;
    assert.equal(rows(long.length + 2 + 2 + 5), 1);
    assert.deepEqual(drawn.map((t) => t.children), [[' Short '], [' Why? ']]);
  }
});

test('without a tip the button is marked while something waits behind it', async () => {
  const raw = TUI().coach_page_quiet_62 as object;
  for (const columns of [46, 62, 80, 105]) {
    for (const [waiting, label] of [[undefined, MORE], ['watch', `${MORE} ◐`], ['act', `${MORE} ●`]] as const) {
      const { tree } = await draw(coachPageOf({ page: { ...raw, waiting } })!, columns);
      const button = all(tree, 'Button').find((b) => b.props?.key === 'coach-page-why');
      assert.equal(button?.props?.label, label, `${columns}`);
    }
  }
  // With a tip the button is `Why?`, and the tip is the news.
  const { tree } = await draw(coachPageOf({ page: { ...(TUI().coach_page_fresh_62 as object), waiting: 'act' } })!, 62);
  assert.equal(all(tree, 'Button').find((b) => b.props?.key === 'coach-page-why')?.props?.label, 'Why?');
});

test('a rule is copied, the agents opened, and a tip to read has no first button', async () => {
  const page = tuiPage('fresh_62');
  const withButton = (button: CoachPage['tip']['button']) => {
    const raw = TUI().coach_page_fresh_62 as { tip: object };
    return modelOf({ ...fixture<object>('coach'), page: { ...raw, tip: { ...raw.tip, prompt: null, button } } });
  };
  const b = { label: 'Copy the rule', short: 'Copy the rule', text: 'Bash(gh pr:*)' };
  for (const [button, want] of [
    [{ ...b, kind: 'copy_rule' }, 'copy Bash(gh pr:*) allow_rule'],
    [{ ...b, kind: 'copy_setting' }, 'copy Bash(gh pr:*) setting'],
    [{ ...b, kind: 'agents' }, 'agents'],
  ] as const) {
    const { did } = await view(withButton(button), 62);
    presses.get('coach-page-do')!();
    assert.deepEqual(did, [want]);
  }
  const { lines } = await view(withButton(null), 62);
  assert.ok(!presses.has('coach-page-do') && presses.has('coach-page-snooze') && presses.has('coach-page-why'));
  assert.ok(!lines.join('\n').includes('▎'), 'no prompt');
  assert.ok(page.tip.button !== null);
});

test('limits and later tips are one press away, and 0 goes back', async () => {
  for (const name of ['coach-b', 'coach-cold', 'coach-explore']) {
    const model = modelOf(fixture(name));
    const page = await view(model, 62);
    assert.ok(!page.lines.join('\n').includes('limits  '), name);
    presses.get('coach-page-why')!();
    assert.deepEqual(page.did, ['body why'], name);
    const why = await view(reduce(model, { type: 'coach.body', body: 'why' }), 62);
    const text = why.lines.join('\n');
    assert.match(why.lines[0]!, /^─── coach ─+ 0: coach ───$/, name);
    assert.equal(why.lines[0]!.length, 62);
    for (const said of ['Up next', 'Session', ' limits ', ' context ', ' rework ']) assert.ok(text.includes(said), `${name}: ${said}`);
    presses.get('coach-back')!();
    assert.deepEqual(why.did, ['body page'], name);
  }
});

test('nothing to do: the chart, the band and both rows, no first button and no Snooze', async () => {
  for (const columns of WIDTHS) {
    const { lines, tree } = await draw(tuiPage(`quiet_${columns}`), columns);
    const text = lines.join('\n');
    for (const said of ['Nothing to do right now', MORE, 'Cache', 'Tests', '█']) assert.ok(text.includes(said), `${columns}: ${said}`);
    assert.deepEqual(keys(tree).filter((k) => /^coach-page-(do|snooze|why)$/.test(k)), ['coach-page-why'], `${columns}`);
  }
});

test('under 60 one row of chart, stacked, and beside from 100; nothing overflows from 20 to 200', async () => {
  assert.deepEqual([40, 59, 60, 99, 100, 190].map((w) => coachLayout(w, true).form), ['narrow', 'narrow', 'stacked', 'stacked', 'beside', 'beside']);
  assert.deepEqual([50, 62, 80, 99, 100, 105, 190].map((w) => [coachLayout(w, true).slots, coachLayout(w, false).slots]), [[15, 24], [14, 20], [20, 26], [26, 32], [9, 15], [11, 17], [35, 41]]);
  for (const name of ['fresh_62', 'long_190', 'retry_62', 'r_62', 'quiet_62', 'empty_62']) {
    for (let columns = 20; columns <= 200; columns += columns < 110 ? 3 : 15) {
      const { lines } = await draw(tuiPage(name), columns);
      for (const l of lines) assert.ok([...l].length <= columns, `${name} at ${columns}: ${l}`);
      const buttons = lines.filter((l) => /Why\?|Limits and later/.test(l));
      assert.equal(buttons.length, 1, `${name} at ${columns}: the way to the rest`);
    }
  }
});

test('an older cctop keeps its cards', async () => {
  const { page: _page, ...older } = fixture<Record<string, unknown>>('coach-b');
  assert.equal(coachPageOf(older), null);
  const { lines, tree } = await view(modelOf(older), 62);
  assert.ok(lines[0]!.startsWith('╭') && lines.some((l) => l.includes('Up next')));
  assert.ok(!keys(tree).some((k) => k.startsWith('coach-page')));
  assert.equal(screenOf(modelOf(older)), null);
  assert.equal(screenOf(modelOf(fixture('coach-b'))), 'coach');
  assert.equal(screenOf(reduce(modelOf(fixture('coach-b')), { type: 'coach.body', body: 'why' })), null);
});

test('Rust gives both charts the box the pane gives them, and plans the same pictures', () => {
  const pin = fixture<Pin>('pane-boxes');
  assert.ok(pin.coach.length >= 40);
  assert.ok(pin.coach.some((e) => e.boxes.length === 2), 'one with the block after /clear');
  for (const e of pin.coach) {
    const p = coachPageOf({ page: e.page });
    assert.ok(p, e.fixture);
    const jobs = coachJobs(p, e.columns);
    const got = jobs.map((j) => ({ key: j.key, cols: j.cols, rows: j.rows, widest: j.widest ?? j.cols, cells_only: j.cells }));
    assert.deepEqual(got, e.boxes.map(({ sha256: _d, sha256_light: _l, ...rest }) => rest), `${e.fixture} at ${e.columns}`);
    for (const [size, planned] of Object.entries(e.plan)) {
      const [w, tall] = size.split('x').map(Number);
      assert.deepEqual([...imagePlan(jobs, 'image', { w: w ?? 16, h: tall ?? 32 })], planned, `${e.fixture} at ${e.columns}, ${size}`);
    }
  }
});

test('the newest drawing is taken: the answer\'s own, else the engine\'s', () => {
  const page = tuiPage('fresh_62');
  const drawn = (cells: string): Drawn => ({ key: 'coach-cost', cols: 42, rows: 9, palette: 'dark', cells }) as Drawn;
  const engine = new Map([['coach-cost', drawn('engine')]]);
  assert.equal(coachJobs(page, 62, engine)[0]?.native?.cells, 'engine');
  page.charts[0]!.drawn = drawn('answer');
  assert.equal(coachJobs(page, 62, engine)[0]?.native?.cells, 'answer');
});

test('as pictures: both Images in their boxes, the number and the words beside them as text', async () => {
  const { tree, lines } = await draw(tuiPage('fresh_62'), 62, {}, 'image');
  assert.deepEqual(all(tree, 'Image').map((i) => [i.props?.columns, i.props?.rows]), [[42, 9], [6, 9]]);
  for (const i of all(tree, 'Image')) assert.ok([...String(i.props?.alt)].length <= Number(i.props?.columns));
  const text = lines.join('\n');
  for (const said of ['the cost', 'of turn 1', 'less', '██████']) assert.ok(text.includes(said), said);
});

test('no row is without a character, and the band\'s colour is the urgency\'s', async () => {
  const words = (n: RenderNode): string => (typeof n === 'string' ? n : n.type === 'engine' ? '' : ((n as Node).children ?? []).map(words).join(''));
  for (const name of ['fresh_62', 'empty_62', 'b_105', 'quiet_50', 'long_190']) {
    const { tree } = await draw(tuiPage(name), Number(name.split('_')[1]));
    for (const t of all(tree, 'Text').filter((x) => x.props?.wrap === 'truncate')) assert.notEqual(words(t as RenderNode), '', name);
  }
  for (const palette of ['dark', 'light'] as const) {
    for (const [name, role] of [['retry_62', 'crit'], ['fresh_62', 'warn'], ['b_62', 'accent'], ['quiet_62', 'dim']] as const) {
      const p = tuiPage(name);
      const { tree } = await draw(p, 62, { palette });
      const title = all(tree, 'Text').find((t) => (t.children ?? [])[0] === p.tip.title);
      assert.deepEqual([title?.props?.color, title?.props?.inverse], [PALETTES[palette][role], true], `${name} ${palette}`);
    }
  }
});
