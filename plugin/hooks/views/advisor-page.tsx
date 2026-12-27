// The Advisor page in the pane (#93), drawn from `cctop query advisor-page`:
// what the best tip saves in large digits, the last turn beside one with the
// tip, the tip with its next step and buttons, and behind the last row every
// tip with its evidence. The twin of src/ui/advisor_page.rs, row for row
// (tests/pane/advisor-page.test.ts reads its snapshots); the buttons and the
// row under them are the pane's alone. Under 60 columns the number is a line
// and a bar one row, up to 99 the tip stands under the bars, from 100 beside
// them; without a number the page is always stacked.
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { backRow, buttonRows, pressRow, type BandButton } from './band';
import type { CoachElements } from './coach';
import { FILLED, buttonOf, wrap, type Run, type TipButton } from './coach-page';
import { spared, wrapped, type Item } from './files-page';
import { at, stringAt } from './format';
import { OK, clip, dim, seg, textRow, width, type Line, type Seg } from './frame';
import type { ViewElements } from './overview';
import { PALETTES } from './overview-charts';
import { paintColor } from './timeline';

// ------------------------------------------------------------------ the object

type Pair = [string, string];
export type PageTip = { rule: string; cls: string; title: string; side: string; why: Run[]; next: Run[]; button: TipButton | null };
export type ListedTip = PageTip & { saving: string; evidence: string[]; prompt: string | null; foot: string; about: string | null };
export type AdvisorPage = {
  /** All there is to say before the first call, and with the coach off. */
  empty: string | null;
  /** Above the last turn's bar when there is no tip. */
  quiet: string | null;
  number: { art: string[] | null; label: Pair; line: string } | null;
  bars: { name: string; value: string; share: number; inside: string | null }[];
  tip: PageTip | null;
  /** The row that opens every tip, longest first. */
  rest: string[];
  snoozed: string | null;
  tips: ListedTip[];
  notes: string[];
};

const list = (v: unknown): unknown[] => (Array.isArray(v) ? v : []);
const strings = (v: unknown): string[] => list(v).filter((s): s is string => typeof s === 'string');
/** A field as it came: a blank in it counts. */
const text = (v: unknown, key: string): string => {
  const s = at(v, key);
  return typeof s === 'string' ? s : '';
};
const runs = (v: unknown): Run[] => list(v).map((r) => ({ text: text(r, 'text'), bold: at(r, 'bold') === true }));
const isObject = (v: unknown): boolean => v !== null && typeof v === 'object';
const tipOf = (v: unknown): PageTip => ({
  rule: text(v, 'rule'),
  cls: text(v, 'class'),
  title: text(v, 'title'),
  side: text(v, 'side'),
  why: runs(at(v, 'why')),
  next: runs(at(v, 'next')),
  button: buttonOf(at(v, 'button')),
});

/** The page of an answer, or null before one came and from a `cctop` without the verb (before 0.12.0): the list of today is drawn then. */
export function advisorPageOf(answer: unknown): AdvisorPage | null {
  const [empty, quiet, tip, number] = [stringAt(answer, 'empty'), stringAt(answer, 'quiet'), at(answer, 'tip'), at(answer, 'number')];
  if (empty === null && quiet === null && stringAt(tip, 'title') === null) return null;
  const art = strings(at(number, 'art'));
  const [what = '', when = ''] = strings(at(number, 'label'));
  return {
    empty,
    quiet,
    number: isObject(number) ? { art: art.length === 0 ? null : art, label: [what, when], line: text(number, 'line') } : null,
    bars: list(at(answer, 'bars')).map((b) => {
      const share = at(b, 'share');
      return { name: text(b, 'name'), value: text(b, 'value'), share: typeof share === 'number' && Number.isFinite(share) ? share : 0, inside: stringAt(b, 'inside') };
    }),
    tip: isObject(tip) ? tipOf(tip) : null,
    rest: strings(at(answer, 'rest')),
    snoozed: stringAt(answer, 'snoozed'),
    tips: list(at(answer, 'tips')).map((t) => ({ ...tipOf(t), saving: text(t, 'saving'), evidence: strings(at(t, 'evidence')), prompt: stringAt(t, 'prompt'), foot: text(t, 'foot'), about: stringAt(t, 'about') })),
    notes: strings(at(answer, 'notes')),
  };
}

// ---------------------------------------------------------------- the geometry

/** The cells between the two columns, and between the large number and its label. */
const GAP = 3;
/** The row of the large number on which its label starts. */
const LABEL_ROW = 3;
/** A mark and a blank, before a title. */
const MARK = 2;
/** The most cells of a row of the list: a longer one is hard to read. */
const READABLE = 100;

/** `left`: the cells of the number and the bars; `words`: those of the tip; `barRows`: the rows of a bar. */
export type AdvisorLayout = { form: 'narrow' | 'stacked' | 'beside'; left: number; words: number; barRows: number };

/** The TUI's `layout`. */
export function advisorLayout(p: AdvisorPage, columns: number): AdvisorLayout {
  const inner = Math.max(1, columns - 2);
  // Without a number there is nothing to put beside the tip.
  const form = columns < 60 ? 'narrow' : columns < 100 || p.number === null ? 'stacked' : 'beside';
  const beside = Math.min(57, 40 + Math.floor(Math.max(0, inner - 98) / 4));
  const [left, words] = form === 'beside' ? [inner - beside - GAP, beside] : [inner, inner];
  return { form, left, words, barRows: form === 'narrow' ? 1 : 3 };
}

/** The first form that leaves the row's last two cells free for the `›`. */
function restOf(p: AdvisorPage, w: number): string | null {
  const most = Math.max(1, w - MARK);
  const shortest = p.rest.at(-1);
  if (shortest === undefined) return null;
  return p.rest.find((r) => width(r) <= most) ?? clip(shortest, most);
}

// -------------------------------------------------------------------- the rows

export type AdvisorActions = {
  /** The tip's one action, as the Coach's: fills an empty prompt box (never sends), copies a rule or a setting, or opens the agents view. */
  press(b: TipButton): void;
  snooze(rule: string): void;
  /** Every tip behind the page; and back. */
  show(body: 'page' | 'list'): void;
};

export type AdvisorPageInput = {
  /** With the Button where the pane can act. */
  el: ViewElements & Partial<Pick<CoachElements, 'Button'>>;
  palette: Palette;
  /** The text the pane last put in the prompt box. */
  filled?: string | null;
  /** The rows the page has, where the pane knows: with fewer than it takes the blank ones go. */
  height?: number;
  /** No colours (`NO_COLOR`). */
  isMono?: boolean;
  actions?: AdvisorActions;
};

/** The band's colours, on the mark before a title. */
const CLASS: Record<string, 'crit' | 'warn' | 'accent'> = { NOW: 'crit', NEXT: 'warn', LATER: 'accent' };
const bold = (x: string): Seg => seg(x, { bold: true });
const pad = (n: number): Seg => seg(' '.repeat(Math.max(0, n)));

/** The pieces the page and the list share. */
function painter(input: AdvisorPageInput) {
  const { el, actions } = input;
  const colours = PALETTES[input.palette];
  const row = (line: Line, key?: string): Item => ({ el: textRow(line, el, key) });
  const blank = (): Item => ({ ...row([seg(' ')]), isBlank: true });
  const said = (r: Run[]): Line => r.map((x) => (x.bold ? bold(x.text) : seg(x.text)));

  /** `◆ Start fresh after this task`, and at the right end how soon. */
  const title = (t: PageTip, side: string, w: number): Item[] => {
    const mark = seg('◆ ', { color: colours[CLASS[t.cls] ?? 'accent'], bold: true });
    const lines: Line[] = wrapped(t.title, Math.max(0, w - MARK)).map((x, i) => [i === 0 ? mark : pad(MARK), bold(x)]);
    if (side !== '') {
      const last = lines.at(-1);
      if (last !== undefined && MARK + width(t.title) + MARK + width(side) <= w) last.push(pad(w - MARK - width(t.title) - width(side)), dim(side));
      else lines.push([pad(w - width(side)), dim(clip(side, w))]);
    }
    return lines.map((x) => row(x, 'advice_saving'));
  };

  const next = (t: PageTip, w: number, indent = 0): Item[] => {
    if (t.next.length === 0) return [];
    return wrap([{ text: 'Next:', bold: true }, { text: ' ', bold: false }, ...t.next], Math.max(1, w)).map((r, i) => {
      const line = i === 0 ? [seg('Next:', { color: colours.accent, bold: true }), ...said([{ ...r[0]!, text: r[0]!.text.replace(/^Next:/, '') }, ...r.slice(1)])] : said(r);
      return row([pad(indent), ...line].filter((x) => x.text !== ''));
    });
  };

  /** The tip's one action and `Snooze`, then whether its prompt is in the box. */
  const buttons = (t: PageTip, w: number, key: string): Item[] => {
    const Button = el.Button;
    if (actions === undefined || Button === undefined) return [];
    const b = t.button;
    const all: BandButton[] = [
      ...(b === null ? [] : [{ id: 'do' as const, label: b.label, short: b.short, press: () => actions.press(b) }]),
      { id: 'snooze', label: 'Snooze', press: () => actions.snooze(t.rule) },
    ];
    const isFilled = b?.kind === 'fill' && typeof input.filled === 'string' && input.filled === b.text;
    return [...buttonRows(all, w, input.palette, { ...el, Button }, key).map((x): Item => ({ el: x })), isFilled ? row([seg(clip(FILLED, w), { color: OK })]) : blank()];
  };
  return { colours, row, blank, said, title, next, buttons };
}

/** The whole page at `columns`; the pane's body scrolls. */
export function renderAdvisorPage(p: AdvisorPage, columns: number, input: AdvisorPageInput): RenderElement {
  const { el, actions } = input;
  const { Box, Text, Button } = el;
  const { colours, row, blank, said, title, next, buttons } = painter(input);
  const l = advisorLayout(p, columns);
  const w = l.left;

  /** A whole cell of a digit is painted to its edges, as a chart's is. */
  const digits = (art: string, label: Seg | null): Item => ({
    el: (
      <Box key="advice_saving" flexDirection="row">
        <Text wrap="truncate">
          {(art.match(/ +|█+|[^ █]+/g) ?? [' ']).map((run) =>
            run.startsWith(' ') ? run : <Text color={colours.fg} {...(run.startsWith('█') ? { backgroundColor: colours.fg } : {})}>{run}</Text>,
          )}
        </Text>
        {label === null ? null : textRow([pad(GAP), label], el)}
      </Box>
    ),
  });

  const number = (): Item[] => {
    const n = p.number;
    if (n === null) return [];
    const from = width(n.art?.[0] ?? '');
    if (n.art === null || l.form === 'narrow' || from > w) return wrapped(n.line, w).map((x) => row([bold(x)], 'advice_saving'));
    const hasRoom = n.label.every((x) => from + GAP + width(x) <= w);
    const labels = hasRoom ? [bold(n.label[0]), dim(n.label[1])] : [];
    // Without `about $1.80 `, which stands above it.
    const under = hasRoom ? [] : wrapped(n.line.split(' ').slice(2).join(' '), w);
    return [row([dim('about')], 'advice_saving'), ...n.art.map((x, i) => digits(x, labels[i - LABEL_ROW] ?? null)), ...under.map((x) => row([bold(x)], 'advice_saving'))];
  };

  const bar = (b: AdvisorPage['bars'][number], color: string, key: string): Item[] => {
    const fits = width(b.name) + 1 + width(b.value) <= w;
    const heads: Line[] = fits ? [[bold(b.name), pad(w - width(b.name) - width(b.value)), bold(b.value)]] : [[bold(b.name)], [pad(w - width(b.value)), bold(b.value)]];
    const n = Math.min(w, Math.max(1, Math.round(b.share * w)));
    const inside = b.inside !== null && n + MARK + width(b.inside) < w ? b.inside : null;
    const track = input.isMono === true ? {} : { bg: colours.track };
    const cells = Array.from({ length: l.barRows }, (_, i): Line => {
      const full = seg('█'.repeat(n), { color, bg: color });
      if (inside === null || i !== Math.floor(l.barRows / 2)) return [full, seg(' '.repeat(w - n), track)];
      return [full, seg(' '.repeat(MARK), track), seg(inside, { ...track, color: colours.fg, bold: true }), seg(' '.repeat(w - n - MARK - width(inside)), track)];
    });
    return [...heads, ...cells].map((x) => row(x.filter((s) => s.text !== ''), key));
  };

  const amount = (): Item[] => [
    ...number(),
    ...p.bars.flatMap((b, i) => {
      // A turn that cost what it should is no news.
      const color = i > 0 ? colours.accent : paintColor(p.quiet === null ? 'strong' : 'rest', input.palette);
      return [blank(), ...bar(b, color, i > 0 && b.name.includes('/clear') ? 'cost_after_clear' : 'advice_saving')];
    }),
  ];

  /** The tip, its next step, its buttons, and the row that opens every tip. */
  const tip = (room: number): Item[] => {
    const t = p.tip;
    if (t === null) return [];
    const pressed = buttons(t, room, 'advisor-page');
    const out = [blank(), ...title(t, t.side, room), ...wrap(t.why, Math.max(1, room)).map((r) => row(said(r))), ...next(t, room), ...(pressed.length === 0 ? [] : [blank(), ...pressed])];
    const rest = restOf(p, room);
    if (rest === null) return out;
    if (pressed.length === 0) out.push(blank());
    if (actions === undefined || Button === undefined) out.push(row([dim(rest)]));
    else out.push({ el: <Box key="advisor-page-rest-row" flexDirection="row">{pressRow([dim(rest)], room, input.palette, { ...el, Button }, 'advisor-page-rest', () => actions.show('list'))}</Box> });
    return out;
  };

  const first = l.form === 'narrow' ? [] : [blank()];
  const stacked = (items: Item[]): RenderElement => (
    <Box flexDirection="column" paddingLeft={1}>
      {spared(items, input.height).map((x) => x.el)}
    </Box>
  );
  if (p.empty !== null) return stacked([...first, ...wrapped(p.empty, w).map((x) => row([dim(x)], 'advice_saving'))]);
  if (p.tip === null) {
    const quiet = p.quiet === null ? [] : wrapped(p.quiet, w).map((x) => row([bold(x)], 'advice_saving'));
    const snoozed = p.snoozed === null ? [] : [blank(), ...wrapped(p.snoozed, w).map((x) => row([dim(x)]))];
    return stacked([...first, ...quiet, ...amount(), ...snoozed]);
  }
  // Nothing stands above a tip without a number.
  if (p.number === null) return stacked(tip(w));
  if (l.form !== 'beside') return stacked([...first, ...amount(), ...tip(w)]);
  const column = (key: string, cells: number, items: Item[]): RenderElement => (
    <Box key={key} flexDirection="column" width={cells} flexShrink={0}>
      {items.map((x) => x.el)}
    </Box>
  );
  return (
    <Box flexDirection="row" paddingLeft={1}>
      {column('advisor-left', w, [...first, ...amount()])}
      <Box width={GAP} flexShrink={0} />
      {column('advisor-right', l.words, tip(l.words))}
    </Box>
  );
}

/** Every tip with its evidence, its prompt and its buttons (the TUI's `list_rows`); the row after the buttons is the blank one between two tips. */
export function renderTips(p: AdvisorPage, columns: number, input: AdvisorPageInput): RenderElement {
  const { el, actions } = input;
  const { Box, Button } = el;
  const { colours, row, blank, said, title, next, buttons } = painter(input);
  const w = Math.min(READABLE, Math.max(1, columns - 2));
  const inside = Math.max(1, w - MARK);
  const dims = (x: string): Item[] => wrapped(x, inside).map((r) => row([pad(MARK), dim(r)]));
  const listed = (t: ListedTip, i: number): Item[] => {
    const pressed = buttons(t, inside, `advisor-tip-${i}`).map((x): Item => ({ el: <Box paddingLeft={MARK}>{x.el}</Box> }));
    return [
      ...title(t, [t.side, t.saving].filter((x) => x !== '').join(' · '), w),
      ...wrap(t.why, inside).map((r) => row([pad(MARK), ...said(r)])),
      ...t.evidence.flatMap((fact) => wrapped(fact, inside - MARK).map((r, k) => row([pad(MARK), dim(k === 0 ? '· ' : '  '), dim(r)]))),
      ...next(t, inside, MARK),
      ...(t.prompt === null ? [] : wrapped(t.prompt, inside - MARK).map((r) => row([pad(MARK), seg('▎', { color: colours.accent }), seg(' '), seg(r)]))),
      ...dims(t.foot),
      ...(t.about === null ? [] : dims(t.about)),
      ...(pressed.length > 0 ? pressed : i < p.tips.length - 1 || p.notes.length > 0 ? [blank()] : []),
    ];
  };
  const items = [...p.tips.flatMap(listed), ...p.notes.flatMap((n) => wrapped(n, w).map((r) => row([dim(r)])))];
  return (
    <Box flexDirection="column">
      {backRow('every tip', 'advisor', columns, el, 'advice_saving', Button === undefined || actions === undefined ? undefined : { Button, id: 'advisor-page-back', onPress: () => actions.show('page') })}
      <Box flexDirection="column" paddingLeft={1}>
        {items.map((x) => x.el)}
      </Box>
    </Box>
  );
}
