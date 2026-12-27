import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import type { RenderElement, RenderNode } from 'claude-code';
import { fakeElements, fakeEngine, fakeOn, paneRender, textOf, type ProcessScript } from './harness';
import { register } from '../../plugin/hooks/pane';
import { drawPicture, imagePlan, instantiateCharts, type ChartRenderer, type ChartsMode, type Picture } from '../../plugin/hooks/charts';
import { DETAILS, initialModel, reduce, type Action, type Model } from '../../plugin/hooks/model';
import { coachOf } from '../../plugin/hooks/views/coach';
import { coachPageOf } from '../../plugin/hooks/views/coach-page';
import { NEEDS_BINARY, renderOverview, type OverviewActions } from '../../plugin/hooks/views/overview';
import { LEVEL, PALETTES, overviewOf, pictureJobs, type ChartElements, type Pictures } from '../../plugin/hooks/views/overview-charts';
import { bandOf, pageJobs, pageLayout, pageOf, pageTurns, renderPage, slotScope, type Page, type PageActions } from '../../plugin/hooks/views/overview-page';
import { renderToText } from './render';
import { whole } from './slices';
import { fixture, older } from './fixture';

// The Overview page (#79): the pages the TUI drew (page-rows.json, written by
// src/ui/overview_page.rs beside its snapshots) drawn by the pane, the band
// and the buttons above them, and what a press opens.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses) as unknown as ChartElements;
const WIDTHS = [50, 62, 80, 105, 122, 190];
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

async function picturesOf(jobs: ReturnType<typeof pageJobs>, mode: ChartsMode = 'cells'): Promise<Pictures> {
  const wasm = await renderer();
  const plan = imagePlan(jobs, mode);
  const out = new Map<string, Picture>();
  for (const job of jobs) {
    const p = drawPicture(wasm, job, plan.has(job.key) ? 'image' : 'cells');
    if (p !== null) out.set(job.key, p);
  }
  return { get: (k) => out.get(k) };
}

const quiet: PageActions = { open: () => undefined, readout: () => undefined, press: () => undefined, snooze: () => undefined, why: () => undefined };

type Opts = { band?: ReturnType<typeof bandOf>; actions?: PageActions; picked?: number; mode?: ChartsMode };
async function draw(p: Page, columns: number, opts: Opts = {}): Promise<{ tree: RenderElement; lines: string[] }> {
  const pictures = await picturesOf(pageJobs(p, columns), opts.mode);
  const tree = renderPage(p, columns, { el, pictures, band: opts.band ?? null, strip: null, actions: opts.actions ?? quiet, ...(opts.picked === undefined ? {} : { picked: opts.picked }) });
  return { tree, lines: renderToText(tree, columns) };
}

const TUI = (): Record<string, unknown> => fixture('page-rows');
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__overview_page__tests__${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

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

const overviews = (): string[] => readdirSync(join(repo, 'tests', 'pane', 'fixtures')).filter((f) => /^overview.*\.json$/.test(f) && !f.includes('cells')).map((f) => f.replace('.json', ''));

test('the page is the TUI\'s, row for row, at every width of its snapshots', async () => {
  const pages = TUI();
  assert.ok(Object.keys(pages).length >= 16);
  for (const columns of WIDTHS) for (const s of ['b', 'busy60']) assert.ok(`page_${s}_${columns}` in pages, `${s} at ${columns}`);
  for (const [name, query] of Object.entries(pages)) {
    const columns = Number(name.split('_').at(-1));
    const want = snapshot(name);
    const p = pageOf(query);
    assert.ok(p, name);
    // After the blank row that keeps it off the bar of the views.
    assert.deepEqual((await draw(p, columns)).lines.slice(columns < 60 ? 0 : 1), want, name);
    // With a nudge the same rows follow the band and its buttons.
    const band = bandOf(coachOf(fixture('coach-b')), coachPageOf(fixture('coach-b')));
    assert.ok(band);
    const { lines } = await draw(p, columns, { band });
    assert.deepEqual(lines.slice(columns < 60 ? 2 : 6), want, `${name} under a band`);
  }
});

test('a file with a double-width name has the rows of the TUI', async () => {
  const pages = Object.entries(fixture<Record<string, { page: unknown; rows: Record<string, string[]> }>>('wide-rows')).filter(([name]) => name.startsWith('overview '));
  assert.ok(pages.length > 0);
  let wide = 0;
  for (const [name, query] of pages) {
    for (const [at, want] of Object.entries(query.rows)) {
      const columns = Number(at);
      const got = (await draw(pageOf(query)!, columns)).lines.slice(columns < 60 ? 0 : 1);
      while (got.at(-1) === '') got.pop();
      assert.deepEqual(got, want, name);
      wide += got.filter((row) => /[\uff41-\uff5a]/.test(row)).length;
    }
  }
  assert.ok(wide > 0, 'a row with a double-width name');
});

function modelOf(over: unknown, more: Action[] = []): Model {
  const actions: Action[] = [
    { type: 'binary', binary: 'present' },
    { type: 'query', verb: 'dashboard', data: fixture('dashboard-b') },
    { type: 'query', verb: 'overview', data: over },
    ...more,
  ];
  return actions.reduce(reduce, initialModel());
}

/** The whole Overview view, its pictures as cells, with what its presses did. */
async function view(model: Model, columns: number): Promise<{ lines: string[]; tree: RenderElement; did: string[] }> {
  const o = overviewOf(model.query.overview)!;
  const p = pageOf(model.query.overview);
  const detail = Object.prototype.hasOwnProperty.call(DETAILS, model.body) ? DETAILS[model.body as keyof typeof DETAILS] : undefined;
  const jobs = p === null ? pictureJobs(o, columns) : detail === undefined ? pageJobs(p, columns) : pictureJobs(o, columns, undefined, detail);
  const did: string[] = [];
  const nudge: OverviewActions['nudge'] = { fill: (t) => did.push(`fill ${t}`), snooze: (r) => did.push(`snooze ${r}`), copy: (t, k) => did.push(`copy ${t} ${k}`), agents: () => did.push('agents') };
  const actions: OverviewActions = { open: (id) => did.push(`open ${id}`), keys: () => undefined, readout: (c, t) => did.push(`readout ${c} ${t}`), coach: () => did.push('coach'), nudge };
  presses.clear();
  const tree = renderOverview(model, el, columns, 'dock', NOW, { el, actions, charts: { el, pictures: await picturesOf(jobs) } });
  return { lines: renderToText(tree, columns), tree, did };
}

// Claude Code gives a Text without a character no row: the rows below would
// move up. Every row, blank ones too, holds at least a space.
// Where a picture cannot be drawn its alt is, wrapped at the picture's width:
// past the picture's rows it would lie over the rows below.
test('what stands in for a picture fits its box and names its chart', async () => {
  const picture = { kind: 'image' as const, png: 'AA==' };
  for (const name of overviews()) {
    const p = pageOf(fixture(name));
    if (p === null) continue;
    for (const columns of WIDTHS) {
      const pictures = new Map(pageJobs(p, columns).map((j) => [j.key, { ...picture, cols: j.cols, rows: j.rows }]));
      const tree = renderPage(p, columns, { el, band: null, strip: null, pictures } as never);
      const images = all(tree, 'Image');
      assert.equal(images.length, 4, `${name} at ${columns}`);
      images.forEach((i, n) => {
        const { alt, columns: cols } = i.props as { alt: string; columns: number };
        assert.ok(alt.trim() !== '' && [...alt].length <= cols, `${name} at ${columns}: ${alt} in ${cols}`);
        const title = p.charts[n]!.title;
        assert.ok(alt.startsWith(title.slice(0, cols - 1)), `${alt} for ${title}`);
      });
    }
  }
});

test('no row is without a character', async () => {
  const words = (n: RenderNode): string => (typeof n === 'string' ? n : n.type === 'engine' ? '' : ((n as Node).children ?? []).map(words).join(''));
  const model = modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: fixture('coach-b') }]);
  for (const columns of WIDTHS) {
    const { tree } = await view(model, columns);
    // A row's own Text, not the runs inside it.
    for (const t of all(tree, 'Text').filter((x) => x.props?.wrap === 'truncate')) assert.notEqual(words(t as RenderNode), '', `at ${columns}`);
  }
});

test('at most 37 rows at 62 columns and 27 at 105, band and workflow strip included', async () => {
  for (const name of overviews()) {
    for (const coach of [null, 'coach-b', 'coach-denials']) {
      for (const dash of ['dashboard-b', 'dashboard-wlive']) {
        const model = modelOf(fixture(name), [
          { type: 'query', verb: 'dashboard', data: fixture(dash) },
          ...(coach === null ? [] : [{ type: 'query', verb: 'coach', data: fixture(coach) } as Action]),
        ]);
        for (const [columns, most] of [[62, 37], [105, 27]] as const) {
          const { lines } = await view(model, columns);
          assert.ok(lines.length <= most, `${name} ${coach} ${dash} at ${columns}: ${lines.length} rows\n${lines.join('\n')}`);
          const strips = lines.filter((l) => l.startsWith(' wf ')).length;
          if (dash === 'dashboard-wlive') assert.equal(strips, 1, `${name}: the live run once\n${lines.join('\n')}`);
        }
      }
    }
  }
});

test('every chart shows the same turns: one left edge, one width', async () => {
  for (const name of overviews()) {
    const p = pageOf(fixture(name))!;
    for (const columns of WIDTHS) {
      const { tree } = await draw(p, columns);
      const rasters = all(whole(tree), 'Raster');
      assert.equal(rasters.length, 4, `${name} at ${columns}`);
      assert.equal(new Set(rasters.map((r) => r.props?.columns)).size, 1, `${name} at ${columns}`);
      // What stands left of each is as wide.
      const before = all(tree, 'Box').filter((b) => String(b.props?.key).startsWith('page-before-'));
      assert.deepEqual(before.map((b) => b.props?.width), [9, 9, 9, 9], `${name} at ${columns}`);
      const x = p.charts.map((c) => JSON.stringify([c.spec.x, (c.spec as { fold?: number }).fold ?? null]));
      assert.equal(new Set(x).size, 1, name);
    }
  }
});

/** The colours of a Raster's painted cells in columns `from..to`. */
function colours(r: Node, from: number, to: number): Set<string> {
  const cols = r.props?.columns as number;
  const raw = Buffer.from(r.props?.cells as string, 'base64');
  const v = new DataView(raw.buffer, raw.byteOffset, raw.byteLength);
  const out = new Set<string>();
  for (let i = 0; i * 12 < raw.byteLength; i++) {
    const c = i % cols;
    const [ch, fg] = [v.getUint32(i * 12, true), v.getUint32(i * 12 + 4, true)];
    if (c >= from && c < to && ch !== 0x20 && ch !== 0x2501) out.add(`#${fg.toString(16).padStart(6, '0')}`);
  }
  return out;
}

test('more turns than fit: the newest ones and one grey column, the same in every chart', async () => {
  // 300 turns, the page as each width asks for it.
  const long = fixture<{ entries: { fixture: string; columns: number; body: string | null; overview: number }[]; overviews: unknown[] }>('pane-boxes');
  for (const columns of [62, 105]) {
    const e = long.entries.find((x) => x.fixture === 'long' && x.columns === columns && x.body === null)!;
    const p = pageOf(long.overviews[e.overview])!;
    const n = pageTurns(columns);
    assert.equal(p.slots.length, n);
    assert.equal(p.slots[0]?.label, `‹${301 - n}`);
    const { tree, lines } = await draw(p, columns);
    const numbers = lines.find((l) => l.includes(`‹${301 - n}`))!;
    assert.ok(/ 300( |$)/.test(numbers), numbers);
    const turn = pageLayout(columns).turn;
    for (const r of all(whole(tree), 'Raster')) {
      assert.deepEqual([...colours(r, 0, turn)], ['#888899'], `${String(r.props?.key)} at ${columns}`);
      assert.ok(!colours(r, turn, 99).has('#888899'), `${String(r.props?.key)}: only the fold is grey`);
    }
  }
});

test('no nudge: no band, no buttons, no "Do:" while every chart is Good', async () => {
  const model = modelOf(fixture('overview-b'));
  for (const columns of WIDTHS) {
    const { lines, tree } = await view(model, columns);
    assert.ok(lines.filter((l) => /(^| )Good /.test(l)).length >= 3, lines.join('\n'));
    // A blank row between the bar of the views and the page, where rows are not short.
    assert.equal(lines[0]?.trim() === '', columns >= 60, `${columns}: ${lines[0]}`);
    assert.ok(!lines.some((l) => /Do:|Watch|Act |Snooze|▄▄▄▄▄▄▄▄▄▄▄▄▄/.test(l)), lines.join('\n'));
    assert.equal(all(tree).filter((n) => String(n.props?.key).startsWith('page-band')).length, 0);
  }
});

/** A coach fixture as a `cctop` before the Coach page (#88) answers it. */
const olderBand = (name: string) => {
  const raw = older(name);
  return bandOf(coachOf(raw), coachPageOf(raw));
};

test('the band says the coach\'s title and does what its button does (#88)', async () => {
  const coach = fixture('coach-b');
  const page = coachPageOf(coach)!;
  for (const columns of WIDTHS) {
    const { lines } = await view(modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: coach }]), columns);
    assert.ok(lines[columns < 60 ? 0 : 1]!.startsWith(`   ${page.tip.title}`), lines.slice(0, 2).join('|'));
  }
  // An allow rule: its button copies it, as on the coach's page.
  const rule = { label: 'Copy the rule', short: 'Copy the rule', kind: 'copy_rule', text: 'Bash(gh pr:*)' };
  const raw = coach as { page: { tip: object } };
  const data = { ...raw, page: { ...raw.page, tip: { ...raw.page.tip, button: rule } } };
  const { did, tree } = await view(modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data }]), 80);
  assert.ok(all(tree, 'Button').some((b) => b.props?.label === rule.label));
  presses.get('page-band-do')!();
  assert.deepEqual(did, ['copy Bash(gh pr:*) allow_rule']);
  // A cctop without the page: the nudge's own words.
  assert.equal(olderBand('coach-b')?.title, coachOf(coach)!.nudge!.headline);
});

test('the band says a saving as one, and nothing where there is none (#93)', async () => {
  const coach = (saving: string) => {
    const raw = fixture('coach-fresh') as { nudge: object };
    return { ...raw, nudge: { ...raw.nudge, saving } };
  };
  const fresh = fixture('coach-fresh') as { nudge: { saving: string }; page: { after: { words: string[] } } };
  const usd = fresh.page.after.words[1]!.replace(' less', '');
  assert.equal(fresh.nudge.saving, `≈${usd}/turn`);
  for (const [saving, said] of [[fresh.nudge.saving, `saves ≈${usd}/turn`], ['~152k once', 'saves ~152k once'], ['avoids a hard stop', 'avoids a hard stop'], ['', '']] as const) {
    const { lines } = await view(modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: coach(saving) }]), 80);
    assert.equal(lines[1]!.replace('Start fresh after this task', '').trim(), said, saving);
  }
});

test('a nudge brings the band also when every chart is Good', async () => {
  const model = modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: fixture('coach-b') }]);
  for (const columns of WIDTHS) {
    const { lines, tree } = await view(model, columns);
    const at = columns < 60 ? 0 : 1;
    assert.ok(lines[at]?.startsWith('   Run long commands in the background'), lines[at]);
    // Its saving goes first where the row is too short for both.
    assert.equal(lines[at]?.includes('saves ~9:09 once'), columns >= 62, `${columns}: ${lines[at]}`);
    assert.ok(columns < 60 || /^ ▄+$/.test(lines[0]!), lines[0]);
    const buttons = all(tree, 'Button').filter((b) => String(b.props?.key).startsWith('page-band-'));
    assert.deepEqual(buttons.map((b) => b.props?.key), ['page-band-do', 'page-band-snooze', 'page-band-why'], `${columns}`);
  }
  // Its colour is its urgency, from the charts' palette on both backgrounds.
  for (const palette of ['dark', 'light'] as const) {
    for (const [cls, role] of [['NOW', 'crit'], ['NEXT', 'warn'], ['LATER', 'accent']] as const) {
      const band = { ...olderBand('coach-b')!, cls };
      const tree = renderPage(pageOf(fixture('overview-b'))!, 105, { el, band, strip: null, palette });
      const title = all(tree, 'Text').find((t) => (t.children ?? [])[0] === band.title);
      assert.deepEqual([title?.props?.color, title?.props?.inverse], [PALETTES[palette][role], true], `${cls} ${palette}`);
    }
  }
  // The control arm of the coach's own measurement sees none.
  const hidden = { ...fixture<Record<string, unknown>>('dashboard-b'), exposed: false };
  const { lines } = await view(reduce(model, { type: 'query', verb: 'dashboard', data: hidden }), 105);
  assert.ok(!lines.some((l) => l.includes('Snooze')));
});

test('the first button fills and never sends; the others snooze that rule and open the coach', async () => {
  const model = modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: fixture('coach-b') }]);
  const nudge = coachOf(fixture('coach-b'))!.nudge!;
  const { did } = await view(model, 105);
  for (const k of ['do', 'snooze', 'why']) presses.get(`page-band-${k}`)!();
  assert.deepEqual(did, [`fill ${coachPageOf(fixture('coach-b'))!.tip.prompt}`, `snooze ${nudge.id}`, 'coach']);
  // A nudge to read has no text to put anywhere.
  const read = modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: fixture('coach-waiting') }]);
  const waiting = coachOf(fixture('coach-waiting'))!.nudge!;
  assert.equal(waiting.fixPrompt, null);
  await view(read, 105);
  assert.ok(!presses.has('page-band-do') && presses.has('page-band-snooze'));
});

test('everything of the old overview is one press away, and 0 comes back', async () => {
  const data = older<Record<string, unknown>>('overview-r353');
  const r = modelOf(fixture('overview-r353'));
  const b = modelOf(fixture('overview-b'));
  const seen: string[] = [];
  for (const model of [r, b]) {
    const page = await view(model, 122);
    const keys = [...presses.keys()].filter((k) => k.startsWith('page-open-'));
    assert.deepEqual(keys.sort(), ['1', '2', '3', '4', '5', '6'].map((k) => `page-open-${k}`));
    for (const k of keys) presses.get(k)!();
    assert.deepEqual(page.did, ['open context', 'open limits', 'open cache', 'open cost', 'open work', 'open tools']);
    for (const id of page.did.map((d) => d.slice('open '.length))) {
      const open = await view(reduce(model, { type: 'overview.body', id }), 122);
      assert.match(open.lines[0]!, new RegExp(`^─── ${id} ─+ 0: overview ───$`));
      presses.get('page-back')!();
      assert.deepEqual(open.did, ['open overview'], id);
      seen.push(...open.lines);
    }
  }
  const text = seen.join('\n');
  // The sentences of the old charts, and what the page leaves out.
  for (const c of overviewOf(data)!.charts) assert.ok(text.includes(c.title), c.title);
  for (const what of ['system + tools', 'auto-compact ≈ 367k', '· forecast', 'in an hour', 'How to avoid each rebuild', 'taller = more calls', '5 hours', 'typical']) {
    assert.ok(text.includes(what), `${what} is gone:\n${text}`);
  }
  const warm = modelOf(fixture('overview-cols105-b'), [{ type: 'overview.body', id: 'cache' }]);
  const cache = overviewOf(fixture('overview-cols105-b'))!.charts.find((c) => c.id === 'cache')!;
  assert.equal((await view(warm, 105)).lines.some((l) => l.includes('stays warm')), cache.note !== null);
});

test('a metric\'s name and number are one press', async () => {
  const query = TUI().page_b_105;
  const p = pageOf(query)!;
  const chart = (id: string) => p.charts.find((c) => c.id === id)!;
  for (const columns of WIDTHS) {
    const { tree, did } = await view(modelOf(query), columns);
    const said = (key: string): string | undefined => {
      const b = all(tree, 'Button').find((n) => n.props?.key === key);
      return b === undefined ? undefined : textOf(b as RenderNode);
    };
    const figure = (id: string): string => (columns < 100 ? chart(id).figure : chart(id).figureSide);
    for (const [key, id] of [['page-open-1', 'context'], ['page-open-4', 'cost']] as const) {
      assert.match(said(key)!, new RegExp(`^${chart(id).title} +`), `at ${columns}`);
      assert.ok(said(key)!.endsWith(` ${figure(id)}`), `at ${columns}: ${said(key)}`);
    }
    assert.match(said('page-open-2')!, columns < 62 ? /^Limits/ : /^Limits {2}\S+/, `at ${columns}`);
    // The cache's share stands right of its chart: a press of its own, without a letter.
    const share = all(tree, 'Button').find((n) => n.props?.key === 'page-figure-3');
    assert.equal(textOf(share as RenderNode), chart('cache').figure);
    assert.equal(share?.props?.hotkey, undefined);
    assert.equal(said('page-open-6'), chart('tools').title);
    for (const k of ['page-open-1', 'page-figure-3']) presses.get(k)!();
    assert.deepEqual(did, ['open context', 'open cache']);
  }
  // Where the pane cannot act the words are the same, and nothing is pressed.
  for (const columns of WIDTHS) {
    const plain = renderPage(p, columns, { el, band: null, strip: null });
    assert.equal(all(plain, 'Button').length, 0);
    const pressed = renderPage(p, columns, { el, band: null, strip: null, actions: quiet });
    assert.deepEqual(renderToText(plain, columns), renderToText(pressed, columns), `at ${columns}`);
  }
});

test('a card holds only text', async () => {
  // Claude Code 2.1.332 refuses the tree for a Box or a chart in a Button; the fake elements do too.
  const { Box, Raster, Button, Text } = el;
  const make = Button as unknown as (props: object) => RenderElement;
  const node = (f: unknown, props: object): RenderElement => (f as (props: object) => RenderElement)(props);
  assert.throws(() => make({ label: 'x', children: [node(Box, { children: [] })] }), /more than text/);
  assert.throws(() => make({ label: 'x', children: [node(Text, { children: [node(Raster, {})] })] }), /more than text/);
  const bodies = ['overview', ...Object.keys(DETAILS), 'limits', 'work'];
  let seen = 0;
  for (const id of bodies) {
    const model = modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: fixture('coach-b') }, { type: 'overview.body', id }]);
    for (const columns of WIDTHS) seen += all((await view(model, columns)).tree, 'Button').length;
  }
  assert.ok(seen > 200, String(seen));
});

test('the first twelve rows make sense alone', async () => {
  const model = modelOf(fixture('overview-b'), [{ type: 'query', verb: 'coach', data: fixture('coach-b') }]);
  const top = (await view(model, 50)).lines.slice(0, 12).join('\n');
  for (const what of ['Run long commands in the background', '142k of 1M', '$18.75 so far, at API prices']) assert.ok(top.includes(what), `${what}:\n${top}`);
});

test('the last line says the newest turn, the one pressed, or the one under the pointer', async () => {
  const p = pageOf(fixture('overview-b'))!;
  const turns: number[] = [];
  for (const columns of WIDTHS) {
    const last = async (picked?: number): Promise<string> => {
      const { lines } = await draw(p, columns, { picked, actions: { ...quiet, readout: (t) => turns.push(t) } });
      return lines.find((l) => /^ Turn \d+:/.test(l))!;
    };
    assert.match(await last(), /^ Turn 6: \$0\.36/);
    assert.match(await last(2), /^ Turn 2: \$5\.95/);
    const { tree } = await draw(p, columns);
    for (const s of p.slots) {
      const boxes = all(tree, 'Box').filter((b) => (b.props?.hover as { scope?: string } | undefined)?.scope === slotScope(s.x) && !String(b.props?.key).includes(':'));
      // Beside its columns in the charts (hover.test.ts): its number, always there, and its words, only under the pointer.
      assert.deepEqual(boxes.map((b) => b.props?.display ?? 'shown'), ['shown', 'none'], `${s.label} at ${columns}`);
    }
  }
  await draw(p, 105, { actions: { ...quiet, readout: (t) => turns.push(t) } });
  presses.get('page-turn-3')!();
  assert.deepEqual(turns, [3]);
});

test('the states: Watch, Act, a first turn, no turn, no status line, no binary; nothing overflows', async () => {
  const at = async (name: string, columns = 62): Promise<string> => (await view(modelOf(fixture(name)), columns)).lines.join('\n');
  assert.match(await at('overview-w'), /Watch .* Do: /);
  assert.match(await at('overview-d'), /Act .* Do: /);
  const first = await at('overview-wlive');
  assert.match(first, /The first turn fills it\./);
  assert.match(first, /2: Limits {2}unknown, run cctop install/);
  for (const name of overviews()) {
    const model = modelOf(fixture(name), [{ type: 'query', verb: 'coach', data: fixture('coach-b') }]);
    for (let columns = 20; columns <= 200; columns += columns < 64 ? 1 : 7) {
      const { lines } = await view(model, columns);
      for (const l of lines) assert.ok([...l].length <= columns, `${name} at ${columns}: ${l}`);
    }
  }
  const missing = [{ type: 'binary', binary: 'missing' } as Action].reduce(reduce, initialModel());
  assert.ok(renderToText(renderOverview(missing, el, 62, 'dock', NOW), 62).some((l) => l.includes(NEEDS_BINARY)));
});

test('an older cctop draws the overview it drew before, whatever body is asked', async () => {
  for (const id of ['overview', 'cache']) {
    const { lines } = await view(modelOf(older('overview-b'), [{ type: 'overview.body', id }]), 105);
    assert.ok(lines[1]?.startsWith(' Context window'), lines[1]);
    assert.equal(lines.at(-1), ' spent so far $18.75 at API prices');
  }
});

test('the key\'s and the limit\'s colours are the charts\', the spend has none', async () => {
  const p = pageOf(TUI().page_busy60_105)!;
  const { tree } = await draw(p, 105);
  const texts = all(tree, 'Text').filter((t) => (t.children ?? []).every((c) => typeof c === 'string'));
  const colourOf = (s: string): unknown => texts.find((t) => (t.children ?? []).join('') === s)?.props?.color;
  assert.equal(colourOf('300k'), PALETTES.dark.warn);
  assert.equal(colourOf('▚'), PALETTES.dark.crit);
  assert.equal(colourOf('▐'), PALETTES.dark.s1);
  const spend = texts.find((t) => (t.children ?? []).join('').includes('at API prices'));
  assert.ok(spend !== undefined && spend.props?.color === undefined);
});

test('the limits turn yellow at Watch and red at Act, and are quiet below and from a page without a level', async () => {
  const query = JSON.parse(JSON.stringify(TUI().page_b_105)) as { page: Record<string, unknown> };
  Object.assign(query.page, { limits: '96% of 5 hours, 28% of the week', limits_short: '96% of 5h, 28% of week' });
  for (const [level, want] of [['good', [undefined, true, undefined]], [undefined, [undefined, true, undefined]], ['watch', [LEVEL.watch.color, undefined, true]], ['act', [LEVEL.act.color, undefined, true]]] as const) {
    query.page.limits_level = level;
    for (const columns of WIDTHS) {
      const { tree } = await draw(pageOf(query)!, columns);
      const said = all(tree, 'Text').filter((t) => /^(Watch |Act )?96% of 5/.test(String((t.children ?? [])[0])));
      assert.equal(said.length, 1, `${level} at ${columns}`);
      const word = level === 'watch' ? 'Watch 96%' : level === 'act' ? 'Act 96%' : '96%';
      assert.ok(String((said[0]?.children ?? [])[0]).startsWith(word), `${level} at ${columns}`);
      assert.deepEqual([said[0]?.props?.color, said[0]?.props?.dimColor, said[0]?.props?.bold], want, `${level} at ${columns}`);
    }
  }
});

test('the page stays far under the engine\'s 2000 nodes, and its keyed text rows are metric ids', async () => {
  const band = bandOf(coachOf(fixture('coach-b')), coachPageOf(fixture('coach-b')));
  const wide = await draw(pageOf(TUI().page_busy60_190)!, 190, { band });
  assert.ok(all(wide.tree).length < 1000, `${all(wide.tree).length}`);
  const { tree } = await draw(pageOf(TUI().page_busy60_80)!, 80, { band });
  const ids = new Set([...readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8').matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const keys = all(tree).map((n) => n.props?.key).filter((k): k is string => typeof k === 'string' && !k.startsWith('page-'));
  assert.equal(keys.length, 3, keys.join(' '));
  for (const k of keys) assert.ok(ids.has(k), k);
});

// -- the pane: what a press asks for and draws -------------------------------

const SESSION = 'fake-session';
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const ok = (stdout: string) => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
const VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
const HELP = `Commands:\n${VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n      --columns <COLUMNS>  w\n      --body <BODY>  b\n      --palette <PALETTE>  p\n`;

test('polling, a press on a number asks for that body\'s charts, draws only them, and the page\'s again on the way back', async () => {
  const asked = `cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns 105 --palette dark`;
  const answer = fixture('overview-cols105-b');
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query config': ok(JSON.stringify({ schema: 1, pane: { charts: 'auto' } })),
    'cctop query --help': ok(HELP),
    [asked]: ok(JSON.stringify(answer)),
    [`${asked} --body cache`]: ok(JSON.stringify(answer)),
  };
  for (const verb of VERBS.filter((v) => v !== 'overview')) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb === 'dashboard' ? 'dashboard-b' : verb)));
  const $ = fakeEngine({ env: { HOME: '/home/user', TERM_PROGRAM: 'Apple_Terminal' }, process });
  const { on, dispatch } = fakeOn($, { surface: { columns: 200, bodyColumns: 105 } });
  register(on, {});
  const step = async (ms: number): Promise<void> => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await settle();
  };
  const keys = async (): Promise<string[]> => all(whole((await dispatch<RenderElement>('ui.render', paneRender('cctop', 200, { bodyColumns: 105 })))!), 'Raster').map((r) => String(r.props?.key)).sort();
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  await step(0);
  await dispatch('command.run', { command: 'cctop-pane', args: 'overview', origin: { kind: 'composer' } });
  await step(0);
  await keys();
  await step(1);
  await step(1);
  const page = ['page-cache', 'page-context', 'page-cost', 'page-tools'];
  assert.deepEqual(await keys(), page);
  const queries = (): string[] => $.process.calls.filter((a) => a[2] === 'overview').map((a) => a.join(' '));
  $.ui.press('page-open-3');
  await step(1);
  await step(1);
  assert.equal(queries().at(-1), `${asked} --body cache`);
  assert.deepEqual((await keys()).filter((k) => k !== 'chart-cache-bar'), ['chart-cache']);
  $.ui.press('page-back');
  await step(1);
  await step(1);
  assert.equal(queries().at(-1), asked);
  assert.deepEqual(await keys(), page);
  // A body of the dashboard's rows has no chart; the Overview opens on its page.
  $.ui.press('page-open-2');
  await step(1);
  assert.deepEqual(await keys(), []);
  // The command names the Overview, or opens the pane again: its page.
  const command = async (args: string): Promise<void> => {
    await dispatch('command.run', { command: 'cctop-pane', args, origin: { kind: 'composer' } });
    await step(1);
    await step(1);
  };
  await command('overview');
  assert.deepEqual(await keys(), page);
  $.ui.press('page-open-3');
  await step(1);
  await command('close');
  await command('');
  assert.deepEqual(await keys(), page);
  $.ui.press('page-open-2');
  await step(1);
  // Another view and back: the page again.
  $.ui.press('tools');
  await step(1);
  await keys();
  $.ui.press('overview');
  await step(1);
  await step(1);
  assert.deepEqual(await keys(), page);
});

