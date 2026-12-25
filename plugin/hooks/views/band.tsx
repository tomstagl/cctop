// What the pages have in common around their charts: the band that says what
// to do, the row of its buttons, and the way back from what is behind a page.
import type { RenderElement } from 'claude-code';
import type { Palette } from '../charts';
import { ACCENT, dim, lineWidth, seg, textRow, width, type Line } from './frame';
import type { ViewElements } from './overview';
import type { CoachElements } from './coach';
import { PALETTES, clipChars } from './overview-charts';

/** The band's colour by the nudge's urgency, from the charts' palette like all that is drawn in blocks; grey without a nudge. */
const BAND: Record<string, 'crit' | 'warn' | 'accent'> = { NOW: 'crit', NEXT: 'warn', LATER: 'accent' };

/** What a band says: its title in bold, and at its right end a few words or none. */
export type BandText = { cls: string | null; title: string; side: string };

/** A band `w` cells wide, three rows when `tall` (its edges are half cells): the words at its right end go before its title is cut. */
export function bandRows(b: BandText, w: number, tall: boolean, palette: Palette, el: ViewElements): RenderElement[] {
  const style = { color: PALETTES[palette][b.cls === null ? 'dim' : (BAND[b.cls] ?? 'accent')] };
  const side = b.side !== '' && 2 + width(b.title) + 2 + width(b.side) + 2 <= w ? b.side : '';
  const title = clipChars(b.title, Math.max(1, w - 4));
  const gap = Math.max(0, w - 4 - width(title) - width(side));
  const on = { ...style, inverse: true };
  const said = textRow([seg('  ', on), seg(title, { ...on, bold: true }), seg(' '.repeat(gap), on), seg(`${side}  `, on)], el, 'advice_saving');
  if (!tall) return [said];
  return [textRow([seg('▄'.repeat(w), style)], el), said, textRow([seg('▀'.repeat(w), style)], el)];
}

/** One button of a band; `short`: its label where the row is short; `mark`: a coloured character after it. It names no key: a docked pane reads none. */
export type BandButton = { id: 'do' | 'snooze' | 'why' | 'fix' | 'log'; label: string; short?: string; mark?: { glyph: string; role: 'warn' | 'crit' }; press: () => void };

const buttonCells = (label: string): number => 2 + width(label);

/** The band's buttons in rows of `w` cells, each its label on a grey ground, two cells apart: with their short labels when the long ones do not fit one row. */
export function buttonRows(buttons: BandButton[], w: number, palette: Palette, el: CoachElements, key: string): RenderElement[] {
  const { Box, Button, Text } = el;
  const need = (labels: string[]): number => labels.reduce((n, l) => n + buttonCells(l), 2 * (labels.length - 1));
  const marks = buttons.reduce((n, b) => n + (b.mark === undefined ? 0 : 1 + width(b.mark.glyph)), 0);
  const fits = need(buttons.map((b) => b.label)) + marks <= w;
  const rows: RenderElement[][] = [[]];
  let used = 0;
  for (const b of buttons) {
    const words = fits ? b.label : (b.short ?? b.label);
    const label = b.mark === undefined ? words : `${words} ${b.mark.glyph}`;
    const n = buttonCells(label);
    if (used > 0 && used + 2 + n > w) {
      rows.push([]);
      used = 0;
    }
    const row = rows.at(-1)!;
    if (used > 0) row.push(textRow([seg('  ')], el));
    used += (used > 0 ? 2 : 0) + n;
    row.push(
      <Button key={`${key}-${b.id}`} label={label} plain onPress={b.press}>
        <Text color={PALETTES[palette].fg} backgroundColor={PALETTES[palette].track}>{` ${words} `}</Text>
        {b.mark === undefined ? null : <Text bold color={PALETTES[palette][b.mark.role]} backgroundColor={PALETTES[palette].track}>{`${b.mark.glyph} `}</Text>}
      </Button>,
    );
  }
  return rows.map((row, i) => (
    <Box key={i === 0 ? key : `${key}-${i}`} flexDirection="row">
      {row}
    </Box>
  ));
}

/** A line whose whole row of `w` cells is a press: `›` stands in its last cell. */
export function pressRow(line: Line, w: number, palette: Palette, el: CoachElements, key: string, onPress: () => void): RenderElement {
  const { Button, Text } = el;
  const all = [...line, seg(' '.repeat(Math.max(0, w - 1 - lineWidth(line)))), seg('›', { color: PALETTES[palette].accent, bold: true })];
  return (
    <Button key={key} label={all.map((s) => s.text).join('')} plain onPress={onPress}>
      <Text wrap="truncate">
        {all.map((s) => (
          <Text color={s.color} dimColor={s.dim} bold={s.bold}>
            {s.text}
          </Text>
        ))}
      </Text>
    </Button>
  );
}

/** `─── context ─────── 0: overview ───`: the head of what is behind a page, its way back a press where the pane can act. */
export function backRow(title: string, back: string, columns: number, el: ViewElements, key: string, press?: { Button: CoachElements['Button']; id: string; onPress: () => void }): RenderElement {
  const { Box } = el;
  const head = [dim('─── '), seg(title, { bold: true }), dim(' ')];
  const rule = dim('─'.repeat(Math.max(0, columns - (5 + width(title)) - 1 - width(`0: ${back}`) - 4)));
  if (press === undefined) return textRow([...head, rule, dim(' '), seg('0: ', { color: ACCENT, bold: true }), dim(back), dim(' ───')], el, key);
  const { Button, id, onPress } = press;
  return (
    <Box key={key} flexDirection="row">
      {textRow([...head, rule, dim(' ')], el)}
      <Button key={id} label={back} hotkey="0" plain dimColor onPress={onPress} />
      {textRow([dim(' ───')], el)}
    </Box>
  );
}
