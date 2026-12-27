// When a chart in the pane may ease to its new values (#80), and the steps of
// one such burst. Pure: pane.tsx reads the environment, the setting and the
// focus, and sends the blits. The frames in between are drawn by the engine
// (src/pane_draw.rs `frames`); the pane never makes one itself.
import { canSlice, sliceCells, sliceKey, type ChartsMode, type Span } from './charts';

/** What the pane asks the engine for (`frames`): four steps in between, then the final cells, which an ordinary redraw brings. */
export const MOTION_STEPS = 5;
export const MOTION_STEP_MS = 50;
/** From the render that mounted the new words over the old cells to the first blit. */
export const MOTION_AFTER_MS = 50;
/** Claude Code takes 120 blits a second. */
export const BLITS_PER_STEP = 6;

/** The terminals (`TERM_PROGRAM`) whose CPU was measured with motion on (#84): none yet. */
export const MEASURED: readonly string[] = [];

/** What the decision reads of the environment; every field is absent when the variable is unset. */
export type MotionEnv = {
  /** `CCTOP_PANE_MOTION`: `on` | `off`. */
  override?: string;
  /** `[pane] motion` from `cctop query config`: `auto` | `on` | `off`. */
  config?: string;
  /** `TERM_PROGRAM` and `TERM_PROGRAM_VERSION`: tmux's own inside tmux. */
  termProgram?: string;
  termVersion?: string;
  /** `LC_TERMINAL`: iTerm2 sets it, and it passes through tmux and ssh. */
  lcTerminal?: string;
  tmux?: boolean;
  zellij?: boolean;
  screen?: boolean;
  /** `NO_COLOR` is set: the person asked for a plain terminal. */
  noColor?: boolean;
};

/** Which step of the decision spoke. */
export type MotionWhy = 'no-color' | 'override' | 'config' | 'pictures' | 'iterm2' | 'tmux' | 'multiplexer' | 'measured' | 'unmeasured';
export type MotionChoice = { on: boolean; why: MotionWhy };

/** tmux draws a burst in one piece from 3.7 on; `next-3.7` was built before that. A version nobody can read is an old one. */
function isSteadyTmux(env: MotionEnv): boolean {
  const m = env.termProgram === 'tmux' ? /^(next-)?(\d+)\.(\d+)/.exec(env.termVersion ?? '') : null;
  if (m === null) return false;
  const past = Number(m[2]) * 1000 + Number(m[3]) - 3007;
  return m[1] === undefined ? past >= 0 : past > 0;
}

/**
 * Whether charts may move here. Pictures never do: the engine makes no frames
 * for them, nor does anything with `NO_COLOR`. `CCTOP_PANE_MOTION` beats the terminal, for measuring one. Then
 * `[pane] motion = "off"`; the terminals that pay too much for it or would
 * tear, whatever the setting says; `on`; and without a word from the person
 * only a terminal that was measured.
 */
export function motionChoice(env: MotionEnv, mode: ChartsMode): MotionChoice {
  if (mode === 'image') return { on: false, why: 'pictures' };
  if (env.noColor === true) return { on: false, why: 'no-color' };
  if (env.override === 'on' || env.override === 'off') return { on: env.override === 'on', why: 'override' };
  if (env.config === 'off') return { on: false, why: 'config' };
  if (env.termProgram === 'iTerm.app' || env.lcTerminal === 'iTerm2') return { on: false, why: 'iterm2' };
  if (env.tmux === true && !isSteadyTmux(env)) return { on: false, why: 'tmux' };
  if (env.zellij === true || env.screen === true) return { on: false, why: 'multiplexer' };
  if (env.config === 'on') return { on: true, why: 'config' };
  const isMeasured = env.termProgram !== undefined && MEASURED.includes(env.termProgram);
  return { on: isMeasured, why: isMeasured ? 'measured' : 'unmeasured' };
}

/** Whether a burst may start now, by Claude Code's `prefersReducedMotion` and the window's focus: read before each one, since both can change while the pane is open. A focus nobody knows counts as focused. */
export function mayMove(reduced: unknown, focus: unknown): boolean {
  return reduced !== true && focus !== 'blurred';
}

/** One chart's way: the cells on screen, and the frames before the final ones. `spans` where it is drawn one Raster a turn. */
export type Move = { key: string; cols: number; rows: number; spans?: readonly Span[]; from: string; frames: readonly string[] };
/** One Raster's cells for `$.ui.blit`. */
export type Blit = { key: string; cells: string; columns: number; rows: number };

/** What of a chart differs between two frames: its turns that changed, or the whole where it has none. */
function changed(m: Move, before: string, after: string): Blit[] {
  if (before === after) return [];
  const { key, cols, rows, spans } = m;
  if (spans === undefined || !canSlice({ cells: after, cols, rows }, spans)) return [{ key, cells: after, columns: cols, rows }];
  return spans.flatMap((s) => {
    const cells = sliceCells(after, cols, rows, s);
    return cells === sliceCells(before, cols, rows, s) ? [] : [{ key: sliceKey(key, s.x), cells, columns: s.x1 - s.x0, rows }];
  });
}

/** The blits of a burst, one list a step; null when there is nothing to show, or a step needs more than BLITS_PER_STEP (a new maximum that rescales every turn): the change then shows at once. */
export function burstSteps(moves: readonly Move[]): Blit[][] | null {
  const n = Math.max(0, ...moves.map((m) => m.frames.length));
  const steps = Array.from({ length: n }, (_, k) => moves.flatMap((m) => (k < m.frames.length ? changed(m, k === 0 ? m.from : m.frames[k - 1]!, m.frames[k]!) : [])));
  if (steps.every((s) => s.length === 0) || steps.some((s) => s.length > BLITS_PER_STEP)) return null;
  return steps;
}
