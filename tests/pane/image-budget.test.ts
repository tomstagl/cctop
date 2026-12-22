import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fixture } from './fixture';
import {
  IMAGE_MAX_CELLS,
  IMAGE_RESERVE,
  IMAGE_SOURCE_LIMIT,
  DEFAULT_CELL,
  drawPicture,
  imagePlan,
  instantiateCharts,
  pngBound,
  type CellPx,
  type ChartRenderer,
  type Picture,
  type PictureJob,
} from '../../plugin/hooks/charts';
import { barKey, chartKey, maxTurnsFor, overviewOf, pictureJobs, type Overview } from '../../plugin/hooks/views/overview-charts';

// Which charts are pictures when not all fit what Claude Code takes in one
// tree (#87): the plan is made from the boxes alone, so it holds whatever the
// session's numbers do next.

const repo = join(__dirname, '..', '..', '..');

let rendererP: Promise<ChartRenderer> | null = null;
function renderer(): Promise<ChartRenderer> {
  rendererP ??= (async () => {
    const bytes = readFileSync(join(repo, 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return instantiateCharts(await wa.compile(bytes));
  })();
  return rendererP;
}

/** Every `overview` answer among the fixtures, read from the directory so a new one is covered. */
const OVERVIEWS = readdirSync(join(repo, 'tests', 'pane', 'fixtures'))
  .filter((f) => /^overview(-(?!cells).*)?\.json$/.test(f))
  .map((f) => f.slice(0, -'.json'.length));
/** Pane bodies Claude Code gives (62, 80, 89), the layout's edges, and wide ones; not all charts fit from 190 on. */
const WIDTHS = [60, 62, 72, 80, 89, 107, 122, 152, 190, 204, 256, 340, 470];
const BUDGET = IMAGE_SOURCE_LIMIT - IMAGE_RESERVE;

const load = (name: string): Overview => overviewOf(fixture(name))!;
/** The overview with as many turns as it keeps at this width and the heat map's most tools: the largest boxes a session gets to. */
function full(o: Overview, columns: number): Overview {
  for (const c of o.charts) {
    if (['cost_per_turn', 'cache', 'tool_calls'].includes(c.id)) c.spec.x.to = c.spec.x.from + maxTurnsFor(columns) - 1;
    if (c.id === 'tool_calls') c.spec.series = Array.from({ length: 8 }, (_, i) => c.spec.series[i % c.spec.series.length]!);
  }
  return o;
}
/** A fixture as it is, and grown to its largest at this width. */
const FORMS: [string, (name: string, columns: number) => Overview][] = [
  ['as it is', load],
  ['full', (name, columns) => full(load(name), columns)],
];
const planAt = (o: Overview, columns: number): string[] => [...imagePlan(pictureJobs(o, columns), 'image')].sort();
const planned = (o: Overview, columns: number): PictureJob[] => {
  const jobs = pictureJobs(o, columns);
  const plan = imagePlan(jobs, 'image');
  return jobs.filter((j) => plan.has(j.key));
};
const worstCase = (jobs: PictureJob[]): number => jobs.reduce((sum, j) => sum + pngBound(j.widest ?? j.cols, j.rows), 0);
const bytesOf = (p: Picture | null): number => (p?.kind === 'image' ? Buffer.from(p.png, 'base64').length : 0);
const fitsAnImage = (j: PictureJob): boolean => !j.cells && j.cols <= IMAGE_MAX_CELLS && j.rows <= IMAGE_MAX_CELLS;

test('the overview fixtures are found', () => {
  assert.ok(OVERVIEWS.length >= 7, JSON.stringify(OVERVIEWS));
  for (const name of OVERVIEWS) assert.ok(load(name).charts.length > 0, name);
});

test('pngBound is never below a real PNG, and equals one that does not compress', async () => {
  const wasm = await renderer();
  const cells: CellPx[] = [DEFAULT_CELL, { w: 12, h: 32 }, { w: 15, h: 32 }];
  for (const cell of cells) {
    for (const name of OVERVIEWS) {
      for (const columns of WIDTHS) {
        for (const job of pictureJobs(load(name), columns).filter(fitsAnImage)) {
          const real = bytesOf(drawPicture(wasm, job, 'image', cell));
          assert.ok(real > 0, `${cell.w}x${cell.h} ${name} ${columns} ${job.key}: no PNG`);
          assert.ok(real <= pngBound(job.cols, job.rows, cell), `${cell.w}x${cell.h} ${name} ${columns} ${job.key}: ${real} bytes`);
        }
      }
    }
  }
  // Fixture B's spend chart is stored as it is, so the bound is exact but for
  // the palette entries it leaves free: four bytes each, colour and alpha.
  const spend = pictureJobs(load('overview-b'), 80).find((j) => j.key === chartKey('spend'))!;
  const png = Buffer.from((drawPicture(wasm, spend, 'image') as { png: string }).png, 'base64');
  // PLTE follows the signature (8) and IHDR (25): its length is the next word.
  const palette = new DataView(png.buffer, png.byteOffset).getUint32(33) / 3;
  assert.ok(palette > 0 && palette <= 256, String(palette));
  assert.equal(png.length + (256 - palette) * 4, pngBound(spend.cols, spend.rows));
});

test('no cell size draws a larger picture than 16×32: the budget and the 190-column rule hold for every cell', () => {
  for (let w = 12; w <= 16; w++) {
    const cell: CellPx = { w, h: 32 };
    for (const name of OVERVIEWS) {
      for (const [form, make] of FORMS) {
        for (let columns = 60; columns <= 190; columns++) {
          const jobs = pictureJobs(make(name, columns), columns);
          const images = jobs.filter(fitsAnImage);
          assert.equal(imagePlan(jobs, 'image', cell).size, images.length, `${w} px ${name} ${form} ${columns}`);
          for (const j of jobs) assert.ok(pngBound(j.cols, j.rows, cell) <= pngBound(j.cols, j.rows), `${w} px ${j.key}`);
        }
      }
    }
  }
});

test('the worst case of the planned pictures stays under the limit at every width, for every fixture', () => {
  assert.equal(IMAGE_SOURCE_LIMIT, 2_097_152);
  for (const name of OVERVIEWS) {
    for (const [form, make] of FORMS) {
      for (let columns = 1; columns <= 520; columns++) {
        const jobs = planned(make(name, columns), columns);
        assert.ok(worstCase(jobs) <= BUDGET, `${name} ${form} ${columns}: ${worstCase(jobs)}`);
        for (const j of jobs) assert.ok(fitsAnImage(j), `${name} ${form} ${columns}: ${j.key} cannot be an Image`);
      }
    }
  }
});

test('the real bytes of the planned pictures stay under the limit', async () => {
  const wasm = await renderer();
  for (const name of OVERVIEWS) {
    for (const columns of WIDTHS) {
      for (const [form, make] of FORMS) {
        const total = planned(make(name, columns), columns).reduce((sum, j) => sum + bytesOf(drawPicture(wasm, j, 'image')), 0);
        assert.ok(total <= IMAGE_SOURCE_LIMIT, `${name} ${form} ${columns}: ${total}`);
      }
    }
  }
});

test('up to 190 columns every chart is a picture, however many turns and tools', () => {
  // Claude Code gives the pane 62 columns in a terminal of 140, 80 in one of 180 and 89 in wider ones.
  for (const name of OVERVIEWS) {
    for (const [form, make] of FORMS) {
      for (let columns = 60; columns <= 190; columns++) {
        const jobs = pictureJobs(make(name, columns), columns);
        assert.equal(imagePlan(jobs, 'image').size, jobs.length, `${name} ${form} ${columns}`);
      }
    }
  }
});

test('which charts are pictures when not all fit: the area charts first, then what still does', () => {
  const context = chartKey('context');
  const spend = chartKey('spend');
  const cache = chartKey('cache');
  const tools = chartKey('tool_calls');
  const want: [number, string[]][] = [
    [204, [context, spend, barKey('context'), cache, tools, barKey('cache')]],
    [235, [context, spend, barKey('context'), cache, tools]],
    [256, [context, spend, barKey('context'), cache, barKey('cache')]],
    // Context and its bar are wider than an Image may be.
    [340, [spend, cache, tools, barKey('cache')]],
    [59, []],
  ];
  for (const [columns, keys] of want) {
    const o = full(load('overview-b'), columns);
    assert.deepEqual(planAt(o, columns), keys.sort(), String(columns));
    assert.equal(imagePlan(pictureJobs(o, columns), 'cells').size, 0, `${columns} in cells`);
  }
});

test('new values in the same boxes never change the choice', () => {
  type Raw = { charts: Record<'spec' | 'bar', { series: { points: { y: number }[] }[] } | undefined>[] };
  for (const name of OVERVIEWS) {
    for (const factor of [0.5, 0.9, 1.1, 2]) {
      const raw = JSON.parse(JSON.stringify(fixture(name))) as Raw;
      for (const c of raw.charts) {
        for (const spec of [c.spec, c.bar]) for (const s of spec?.series ?? []) for (const p of s.points) p.y *= factor;
      }
      const moved = overviewOf(raw)!;
      for (const columns of WIDTHS) {
        assert.deepEqual(planAt(moved, columns), planAt(load(name), columns), `${name} ${columns} x${factor}`);
      }
      for (const columns of WIDTHS) {
        assert.deepEqual(planAt(full(moved, columns), columns), planAt(full(load(name), columns), columns), `${name} full ${columns} x${factor}`);
      }
    }
  }
});

test('the countdown running down never changes the choice', () => {
  const notes = ['stays warm ≈ 1 hour', 'stays warm ≈ 59 minutes', 'stays warm ≈ 5 minutes'];
  for (const [form, make] of FORMS) {
    for (let columns = 60; columns <= 520; columns++) {
      const [first, ...rest] = notes.map((note) => {
        const o = make('overview-b', columns);
        o.charts.find((c) => c.id === 'cache')!.note = note;
        return planAt(o, columns);
      });
      for (const plan of rest) assert.deepEqual(plan, first, `${form} ${columns}`);
    }
  }
});

test('the labels of a dollar or token axis never change the choice', () => {
  // The spend forecast moves with the clock alone, and $5 has a wider middle
  // label ($2.50) than $4 or $6: one cell less for the chart beside it.
  const tops: Record<string, number[]> = { spend: [3, 4, 5, 6, 15, 20, 25, 100, 2500], cost_per_turn: [0.5, 2, 12.5, 100], context: [200_000, 1_000_000] };
  for (const name of OVERVIEWS) {
    for (const [form, make] of FORMS) {
      for (let columns = 60; columns <= 520; columns++) {
        const o = make(name, columns);
        for (const [id, values] of Object.entries(tops)) {
          const y = o.charts.find((c) => c.id === id)!.spec.y;
          const was = y.to;
          const plans = values.map((to) => {
            y.to = to;
            return planAt(o, columns);
          });
          y.to = was;
          for (const [i, plan] of plans.entries()) assert.deepEqual(plan, plans[0], `${name} ${form} ${columns}: ${id} up to ${values[0]} and ${values[i]}`);
        }
      }
    }
  }
});

test('the same overview gives the same plan', () => {
  const first = WIDTHS.map((columns) => planAt(load('overview-b'), columns));
  for (const name of OVERVIEWS) for (const columns of [...WIDTHS].reverse()) planAt(load(name), columns);
  assert.deepEqual(WIDTHS.map((columns) => planAt(load('overview-b'), columns)), first);
});

test('the budget holds while a session grows turn by turn', () => {
  const area = [chartKey('context'), chartKey('spend')];
  for (const columns of WIDTHS) {
    let atOne: string[] | null = null;
    for (let n = 1; n <= maxTurnsFor(columns); n++) {
      const o = load('overview-b');
      for (const c of o.charts) if (['cost_per_turn', 'cache', 'tool_calls'].includes(c.id)) c.spec.x.to = c.spec.x.from + n - 1;
      const jobs = planned(o, columns);
      assert.ok(worstCase(jobs) <= BUDGET, `${columns}, ${n} turns: ${worstCase(jobs)}`);
      const areas = jobs.map((j) => j.key).filter((k) => area.includes(k));
      atOne ??= areas;
      assert.deepEqual(areas, atOne, `${columns}, ${n} turns`);
    }
  }
});
