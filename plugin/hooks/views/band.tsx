// The band above the prompt (POC 4, `AbovePrompt`): one row with the nudge
// in the slot and its two main actions, numbered so a bare digit presses
// them once the band is focused. Drawn only while there is something to act
// on that has not been acted on (the person's ruling, 2026-11-30): a NOW or
// NEXT nudge, not `acting`, whose fix is not already in the prompt box and
// none of whose actions the person pressed. The pane hook decides when the
// band shows at all (`surfacesOn`); this file is what it draws.
import type { RenderElement } from 'claude-code';
import { nudgeKey, type Model } from '../model';
import { CRIT, WARN, buttonCells, buttonWidth, BUTTON_GAP, clip, seg, textRow, width, type FrameElements, type Line } from './frame';
import { fillTexts, mainButtons, type Coach, type CoachActions, type Nudge } from './coach';

/** Shown for NOW while a turn runs: the stop is the person's Esc, never a button. */
export const ESC_HINT = 'Esc stops the turn';
/** The fewest headline cells kept before buttons are dropped. */
const MIN_HEADLINE = 8;

/** The slot's nudge when the band has something to show, else null. */
export function bandNudge(c: Coach | null, model: Pick<Model, 'coachActed' | 'coachFilled'>): Nudge | null {
  const n = c?.nudge ?? null;
  if (n === null || (n.cls !== 'NOW' && n.cls !== 'NEXT') || n.acting) return null;
  if (model.coachActed === nudgeKey(n)) return null;
  if (model.coachFilled !== null && fillTexts(n).includes(model.coachFilled)) return null;
  return n;
}

/**
 * One row `columns` wide at most: the class badge, the headline, the two
 * buttons, and the Esc hint for NOW while working. Too wide: the hint goes
 * first, then the headline is cut (to MIN_HEADLINE), then buttons from the
 * right.
 */
export function bandTree(n: Nudge, columns: number, isWorking: boolean, el: FrameElements, actions: CoachActions): RenderElement {
  const { Box, Button } = el;
  const badge = seg(` ${n.cls} `, { inverse: true, bold: true, color: n.cls === 'NOW' ? CRIT : WARN });
  const lead = width(badge.text) + 1;
  let buttons = Button === undefined ? [] : mainButtons(n, `band-${n.firedAt ?? 0}`, actions, true);
  const buttonsWidth = (bs: typeof buttons): number => bs.reduce((w, b, i) => w + (i === 0 ? 0 : BUTTON_GAP) + buttonWidth(b), 0);
  const hint = `   ${ESC_HINT}`;
  const wantHint = n.cls === 'NOW' && isWorking;
  const room = (bs: typeof buttons, withHint: boolean): number =>
    columns - lead - (bs.length > 0 ? 2 + buttonsWidth(bs) : 0) - (withHint ? width(hint) : 0);
  const showHint = wantHint && room(buttons, true) >= width(n.headline);
  while (buttons.length > 0 && room(buttons, showHint) < MIN_HEADLINE) buttons = buttons.slice(0, -1);
  const headline = clip(n.headline, Math.max(1, room(buttons, showHint)));
  const head: Line = [badge, seg(' '), seg(headline, { bold: true })];
  if (buttons.length > 0) head.push(seg('  '));
  const cells = Button === undefined || buttons.length === 0 ? { parts: [], used: 0 } : buttonCells(buttons, buttonsWidth(buttons), el, Button);
  return (
    <Box flexDirection="row">
      {textRow(head, el)}
      {cells.parts}
      {showHint && textRow([seg(hint, { dim: true })], el)}
    </Box>
  );
}
