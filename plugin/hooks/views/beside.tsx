// The gauges beside the prompt (POC 4, `BesidePrompt`): ctx and the 5h
// window as small bars, the cache's time left and the spend with its
// cost-per-turn sparkline. A cell takes the width it measures, so it is
// drawn at one of three fixed widths (BESIDE_STEPS) and never jitters as
// the numbers move; below the narrowest it is not drawn. The pane hook
// decides when it shows at all (`surfacesOn`); this file is what it draws.
import type { RenderElement } from 'claude-code';
import { at, DASH, formatAgo, formatUsd, measured } from './format';
import { CRIT, OK, band, fit, gauge, pad, seg, sparkline, textRow, width, type Line } from './frame';
import type { ViewElements } from './overview';
import { exhaustionBeforeReset } from './statusline';

/** The only widths the cell is drawn at, widest first. */
export const BESIDE_STEPS = [24, 18, 10] as const;
/** The bar's cells at the two wide steps. */
const BAR = { 24: 13, 18: 7 } as const;

type Gauge = { label: string; ratio: number | null; flag: boolean };

function percent(ratio: number | null): string {
  return ratio === null ? DASH : `${Math.round(ratio * 100)}%`;
}

function gaugeRow(g: Gauge, step: 24 | 18 | 10): Line {
  const color = g.ratio === null ? undefined : band(g.ratio, 0.5, 0.8);
  const pct = seg(percent(g.ratio), color === undefined ? { dim: true } : { color });
  const flag = seg(g.flag ? '!' : '', { bold: true, color: CRIT });
  if (step === 10) {
    // `ctx    40%`, `5h    62%!`: the label, the figure right-aligned.
    const room = step - width(g.label) - width(flag.text);
    return [seg(g.label), { ...pct, text: pad(pct.text, room, true) }, flag];
  }
  const bar = gauge(g.ratio ?? 0, BAR[step], color ?? OK);
  return [seg(pad(g.label, 4)), ...bar, seg(' '), { ...pct, text: pad(pct.text, 4, true) }, seg(' '), flag, seg(g.flag ? '' : ' ')];
}

function cacheText(summary: unknown): string {
  if (at(summary, 'cache', 'warm', 'value') === false) return 'cache cold';
  const left = measured(summary, 'cache', 'expires_in');
  return `cache ${left === null ? DASH : formatAgo(left.value)}`;
}

/** The per-turn costs of the overview's `cost_per_turn` chart; empty without one. */
function perTurn(overview: unknown): number[] {
  const charts = at(overview, 'charts');
  if (!Array.isArray(charts)) return [];
  const chart = charts.find((c) => at(c, 'id') === 'cost_per_turn');
  const points = at(chart, 'spec', 'series');
  const first = Array.isArray(points) ? at(points[0], 'points') : undefined;
  if (!Array.isArray(first)) return [];
  return first.map((p) => at(p, 'y')).filter((y): y is number => typeof y === 'number' && Number.isFinite(y));
}

/**
 * Three rows, each exactly the widest step that fits `maxColumns` wide, or
 * null when even the narrowest does not. A figure with no source is `—`.
 */
export function besideRows(summary: unknown, overview: unknown, maxColumns: number): Line[] | null {
  const step = BESIDE_STEPS.find((s) => s <= maxColumns);
  if (step === undefined) return null;
  const ctx = measured(summary, 'context', 'ratio');
  const five = measured(summary, 'limits', 'five_hour');

  const rows: Line[] = [
    gaugeRow({ label: 'ctx', ratio: ctx === null ? null : ctx.value, flag: false }, step),
    gaugeRow({ label: '5h', ratio: five === null ? null : five.value / 100, flag: exhaustionBeforeReset(summary) !== null }, step),
  ];
  const cost = measured(summary, 'cost_combined');
  const third: Line = [seg(cacheText(summary))];
  if (step !== 10) third.push(seg('  '), seg(cost === null ? DASH : formatUsd(cost.value)));
  if (step === 24) {
    const used = third.reduce((n, s) => n + width(s.text), 0) + 1;
    const spark = sparkline(perTurn(overview), step - used);
    if (spark !== '') third.push(seg(' '), seg(spark, { color: 'suggestion' }));
  }
  rows.push(third);
  return rows.map((r) => fit(r, step));
}

/** The cell: the rows stacked, one Text each. */
export function besideTree(rows: Line[], el: ViewElements): RenderElement {
  const { Box } = el;
  return <Box flexDirection="column">{rows.map((r, i) => textRow(r, el, `beside-${i}`))}</Box>;
}
