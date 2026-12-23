// The Overview page in the pane (#79), drawn from `page` of `cctop query
// overview`: context, cost, cache and tools over one row of turns, the
// coach's nudge as a band above them. The twin of src/ui/overview_page.rs,
// row for row (tests/pane/overview-page.test.ts reads its snapshots); the
// band and its buttons are the pane's alone. Under 60 columns every chart is
// one row, up to 99 the words stand above each chart, from 100 beside it.
import type { Drawn, PictureJob } from '../charts';
import { at, stringAt } from './format';
import { drawnOf, specOf, type ChartSpec, type Dims, type Level } from './overview-charts';

// ------------------------------------------------------------------ the object

export type Slot = { x: number; label: string; fold: number; readout: string };
export type PageKey = { role: string; glyph: string; text: string; short: string };
export type Brief = { level: Level; text: string; side: string; todo: string | null; metricId: string | null };
export type PageChart = {
  id: string;
  /** The digit of the body behind it. */
  key: string;
  title: string;
  figure: string;
  figureSide: string;
  aside: string;
  asideSide: string;
  brief: Brief;
  spec: ChartSpec;
  top: string;
  bottom: string;
  limit: { y: number; label: string } | null;
  rows: { name: string; total: number }[];
  drawn: Drawn | undefined;
};
export type Page = { slots: Slot[]; charts: PageChart[]; key: PageKey[]; limits: string; limitsShort: string };

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const text = (v: unknown, key: string): string => stringAt(v, key) ?? '';
const num = (v: unknown): number => (typeof v === 'number' && Number.isFinite(v) ? v : 0);

/** The charts of a page, in its order. */
const IDS = ['context', 'cost', 'cache', 'tools'];

function chartOf(c: unknown): PageChart | null {
  const spec = specOf(at(c, 'spec'));
  if (spec === null) return null;
  const level = stringAt(c, 'brief', 'level');
  const limit = at(c, 'limit');
  return {
    id: text(c, 'id'),
    key: text(c, 'key'),
    title: text(c, 'title'),
    figure: text(c, 'figure'),
    figureSide: text(c, 'figure_side'),
    aside: text(c, 'aside'),
    asideSide: text(c, 'aside_side'),
    brief: {
      level: level === 'watch' || level === 'act' ? level : 'good',
      text: stringAt(c, 'brief', 'text') ?? '',
      side: stringAt(c, 'brief', 'side') ?? '',
      todo: stringAt(c, 'brief', 'todo'),
      metricId: stringAt(c, 'brief', 'metric_id'),
    },
    spec,
    top: text(c, 'top'),
    bottom: text(c, 'bottom'),
    limit: limit === null || typeof limit !== 'object' ? null : { y: num(at(limit, 'y')), label: text(limit, 'label') },
    rows: list(at(c, 'rows')).map((r) => ({ name: text(r, 'name'), total: num(at(r, 'total')) })),
    drawn: drawnOf(at(c, 'drawn')),
  };
}

/** The page of an overview answer, or null before one came and from a `cctop` that sends none (before 0.12.0). */
export function pageOf(query: unknown): Page | null {
  const page = at(query, 'page');
  const charts = list(at(page, 'charts')).map(chartOf);
  if (!IDS.every((id, i) => charts[i]?.id === id)) return null;
  return {
    slots: list(at(page, 'slots')).map((s) => ({ x: num(at(s, 'x')), label: text(s, 'label'), fold: num(at(s, 'fold')), readout: text(s, 'readout') })),
    charts: charts.filter((c): c is PageChart => c !== null),
    key: list(at(page, 'key')).map((k) => ({ role: text(k, 'role'), glyph: text(k, 'glyph'), text: text(k, 'text'), short: text(k, 'short') })),
    limits: text(page, 'limits'),
    limitsShort: text(page, 'limits_short'),
  };
}

// ---------------------------------------------------------------- the geometry

/** The labels left of the charts: `3: Cache` and a gap. */
const GUTTER = 9;
/** What stands right of the charts: `300k`, `97%`, a tool's calls. */
const RIGHT = 5;

export type Form = 'narrow' | 'stacked' | 'beside';
/** `inner`: the cells between the margins of one; `turn`: the cells a turn takes, its gap included; `slots`: the turns that fit; `words`: the column beside the charts. */
export type PageLayout = { form: Form; inner: number; turn: number; slots: number; words: number };

/** The TUI's `page_layout`. */
export function pageLayout(columns: number): PageLayout {
  const inner = Math.max(1, columns - 2);
  const form: Form = columns < 60 ? 'narrow' : columns < 100 ? 'stacked' : 'beside';
  const turn = form === 'narrow' ? 2 : form === 'stacked' ? 3 : 4;
  const words = form === 'beside' ? Math.min(48, 32 + Math.floor(Math.max(0, inner - 103) / 4)) : 0;
  const slots = Math.floor(Math.max(0, inner - (GUTTER + RIGHT + (words > 0 ? words + 1 : 0))) / turn);
  return { form, inner, turn, slots: Math.max(1, slots), words };
}

/** The turns the page keeps at this width: what the pane asks `cctop` for (the TUI's `page_turns`). */
export const pageTurns = (columns: number): number => pageLayout(columns).slots;

/** Where a chart is drawn: every chart of a page starts at the same cell and is as wide (the TUI's `page_dims`). */
export function pageDims(p: Page, c: PageChart, columns: number): Dims {
  const l = pageLayout(columns);
  const rows = l.form === 'narrow' || c.id === 'cache' ? 1 : c.id === 'tools' ? Math.max(1, c.rows.length) : l.form === 'beside' && c.id === 'context' ? 6 : 5;
  return { gutter: GUTTER, cols: Math.min(l.slots, Math.max(1, p.slots.length)) * l.turn, rows };
}

/** The picture key of a page's chart. */
export const pageKey = (id: string): string => `page-${id}`;
/** Which charts are pictures first when not all fit (`imagePlan`). */
const PICTURE_ORDER = ['context', 'cost', 'tools', 'cache'];

/** Every picture the page draws at `columns`: what pane.tsx renders off the render hook, each with `cctop`'s own drawing of it when there is one (the engine's before the answer's). */
export function pageJobs(p: Page, columns: number, engine?: ReadonlyMap<string, Drawn>): PictureJob[] {
  const jobs = p.charts.map((c) => {
    const d = pageDims(p, c, columns);
    const native = engine?.get(pageKey(c.id)) ?? c.drawn;
    return { key: pageKey(c.id), spec: c.spec, cols: d.cols, rows: d.rows, cells: pageLayout(columns).form === 'narrow', ...(native ? { native } : {}) };
  });
  const rank = (key: string): number => PICTURE_ORDER.findIndex((id) => pageKey(id) === key);
  return jobs.sort((a, b) => rank(a.key) - rank(b.key));
}
