import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { fixture } from './fixture';
import {
  IMAGE_MAX_CELLS,
  IMAGE_RESERVE,
  IMAGE_SOURCE_LIMIT,
  drawPicture,
  imagePlan,
  instantiateCharts,
  pngBound,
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
/** Pane bodies Claude Code gives (62, 80, 89), the layout's edges, and wide ones. */
const WIDTHS = [60, 62, 72, 80, 89, 107, 122, 152, 256];
const BUDGET = IMAGE_SOURCE_LIMIT - IMAGE_RESERVE;

const load = (name: string): Overview => overviewOf(fixture(name))!;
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
  for (const name of OVERVIEWS) {
    for (const columns of WIDTHS) {
      for (const job of pictureJobs(load(name), columns).filter(fitsAnImage)) {
        const real = bytesOf(drawPicture(wasm, job, 'image'));
        assert.ok(real > 0, `${name} ${columns} ${job.key}: no PNG`);
        assert.ok(real <= pngBound(job.cols, job.rows), `${name} ${columns} ${job.key}: ${real} bytes`);
      }
    }
  }
  // Fixture B's spend chart is stored as it is, so the bound is exact.
  const spend = pictureJobs(load('overview-b'), 80).find((j) => j.key === chartKey('spend'))!;
  assert.equal(bytesOf(drawPicture(wasm, spend, 'image')), pngBound(spend.cols, spend.rows));
});

test('the worst case of the planned pictures stays under the limit at every width, for every fixture', () => {
  assert.equal(IMAGE_SOURCE_LIMIT, 2_097_152);
  for (const name of OVERVIEWS) {
    const o = load(name);
    for (let columns = 1; columns <= 520; columns++) {
      const jobs = planned(o, columns);
      assert.ok(worstCase(jobs) <= BUDGET, `${name} ${columns}: ${worstCase(jobs)}`);
      for (const j of jobs) assert.ok(fitsAnImage(j), `${name} ${columns}: ${j.key} cannot be an Image`);
    }
  }
});

test('the real bytes of the planned pictures stay under the limit', async () => {
  const wasm = await renderer();
  for (const name of OVERVIEWS) {
    for (const columns of WIDTHS) {
      const total = planned(load(name), columns).reduce((sum, j) => sum + bytesOf(drawPicture(wasm, j, 'image')), 0);
      assert.ok(total <= IMAGE_SOURCE_LIMIT, `${name} ${columns}: ${total}`);
    }
  }
});

test('which charts are pictures: the area charts first, then what still fits', () => {
  const o = load('overview-b');
  const context = chartKey('context');
  const spend = chartKey('spend');
  const cache = chartKey('cache');
  const want: [number, string[]][] = [
    [62, [context, spend, barKey('context'), cache]],
    [80, [context, barKey('context'), cache, chartKey('tool_calls'), chartKey('cost_per_turn'), barKey('cache')]],
    [122, [context, cache, barKey('cache')]],
    [256, [spend]],
    [59, []],
  ];
  for (const [columns, keys] of want) {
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
      for (const columns of WIDTHS) assert.deepEqual(planAt(moved, columns), planAt(load(name), columns), `${name} ${columns} x${factor}`);
    }
  }
});

test('the countdown running down never changes the choice', () => {
  const withNote = (note: string): Overview => {
    const o = load('overview-b');
    o.charts.find((c) => c.id === 'cache')!.note = note;
    return o;
  };
  const notes = ['stays warm ≈ 1 hour', 'stays warm ≈ 59 minutes', 'stays warm ≈ 5 minutes'].map(withNote);
  for (let columns = 60; columns <= 300; columns++) {
    const [first, ...rest] = notes.map((o) => planAt(o, columns));
    for (const plan of rest) assert.deepEqual(plan, first, String(columns));
  }
});

test('the labels of a dollar or token axis never change the choice', () => {
  // The spend forecast moves with the clock alone, and $5 has a wider middle
  // label ($2.50) than $4 or $6: one cell less for the chart beside it.
  const tops: Record<string, number[]> = { spend: [3, 4, 5, 6, 15, 20, 25, 100, 2500], cost_per_turn: [0.5, 2, 12.5, 100], context: [200_000, 1_000_000] };
  for (const name of OVERVIEWS) {
    for (const [id, values] of Object.entries(tops)) {
      const moved = values.map((to) => {
        const o = load(name);
        o.charts.find((c) => c.id === id)!.spec.y.to = to;
        return o;
      });
      for (let columns = 60; columns <= 520; columns++) {
        const [first, ...rest] = moved.map((o) => planAt(o, columns));
        for (const [i, plan] of rest.entries()) assert.deepEqual(plan, first, `${name} ${columns}: ${id} up to ${values[0]} and ${values[i + 1]}`);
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
