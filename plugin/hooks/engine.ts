// The pane's side of `cctop serve` (#76, docs/serve.md): one process per open
// pane, held open with `$.process.open`, that loads the session once and
// writes one JSON line when an answer changed. This file holds the line
// splitter, the message parser and the text of what the pane sends. What the
// pane sends is raised as `process.spawn` where other mods can see it, so it
// is verbs, numbers and booleans only: never session text.
import type { Timer } from 'claude-code';
import type { CellPx, Drawn, Palette } from './charts';
import { QUERY_VERBS, type DrawnFor, type QueryData, type QueryVerb } from './model';
import { drawnOf } from './views/overview-charts';

/** One read of a held child: a piece of either pipe, or its exit. */
export type Piece =
  | { stream: 'stdout' | 'stderr'; text: string }
  | { stream: 'stdout' | 'stderr'; base64: string }
  | { exit: { code: number | null; signal: string | null } };

/** The child calls of `$.process` (Claude Code 2.1.337 and later), as pane.tsx spells them. */
export type Children = {
  open(request: { argv: readonly string[] }): Promise<{ token: unknown }>;
  send(args: { token: unknown; text: string }): Promise<void>;
  read(args: { token: unknown }): Promise<Piece>;
  close(args: { token: unknown }): Promise<void>;
};

/**
 * What the pane wants answered, and how often (busy) and whether at all
 * (shown); for an engine that draws (#77), the body width its charts are
 * drawn at (null: none drawn), the cell's pixels for pictures (null: cells)
 * and the in-between frames a changed chart brings (#80; 0 where no chart may move); and
 * the palette they are drawn in (#78); and the detail that is open (#79;
 * null: the page).
 */
export type Want = { verbs: readonly QueryVerb[]; maxTurns: number | null; busy: boolean; shown: boolean; columns: number | null; cell: CellPx | null; frames: number; palette: Palette; body: string | null };

export type EngineMessage =
  | { kind: 'hello'; version: string; verbs: string[]; draws: string[]; palettes: string[] }
  | {
      kind: 'round';
      seq: number;
      ms: number;
      answers: QueryData;
      errors: Partial<Record<QueryVerb, string>>;
      answered: QueryVerb[];
      /** The overview's charts whose drawing changed, by key; null: the box is gone (#77). */
      pictures?: Record<string, Drawn | null>;
      drawnFor?: DrawnFor;
    }
  | { kind: 'failed'; seq: number; ms: number; error: string };

/** How long the engine has to say hello before the pane polls instead. */
export const HELLO_TIMEOUT_MS = 10_000;
/** Sent every heartbeat: the engine ends itself after a minute without a line. */
export const LEASE_TEXT = '{"lease":true}\n';

export function serveArgv(key: string): string[] {
  return ['cctop', 'serve', '--session', key, '--surface', 'pane'];
}

/**
 * Turns pieces into lines. The unfinished tail is kept as a list of pieces
 * and joined only when its newline comes, so a long line in many pieces costs
 * one join. Empty lines are dropped.
 */
export function createLines(): { push(text: string): string[] } {
  let tail: string[] = [];
  return {
    push(text) {
      if (text.indexOf('\n') < 0) {
        if (text !== '') tail.push(text);
        return [];
      }
      const parts = text.split('\n');
      const out: string[] = [];
      for (let i = 0; i < parts.length - 1; i++) {
        const part = parts[i] ?? '';
        const line = tail.length === 0 ? part : (tail.push(part), tail.join(''));
        tail = [];
        if (line !== '') out.push(line);
      }
      const last = parts[parts.length - 1] ?? '';
      if (last !== '') tail.push(last);
      return out;
    },
  };
}

const isVerb = (v: unknown): v is QueryVerb => typeof v === 'string' && (QUERY_VERBS as readonly string[]).includes(v);
const isObject = (v: unknown): v is Record<string, unknown> => typeof v === 'object' && v !== null && !Array.isArray(v);
const isNumber = (v: unknown): v is number => typeof v === 'number' && Number.isFinite(v);

/** What a round's pictures were drawn for, or undefined when it says none. */
function drawnForOf(v: unknown): DrawnFor | undefined {
  if (!isObject(v) || !isNumber(v.columns)) return undefined;
  const palette = v.palette === 'light' ? 'light' : 'dark';
  // An engine before #79 names no body: it draws the one overview it has.
  const body = typeof v.body === 'string' ? v.body : null;
  if (v.cell === null || v.cell === undefined) return { columns: v.columns, cell: null, palette, body };
  if (!isObject(v.cell) || !isNumber(v.cell.w) || !isNumber(v.cell.h)) return undefined;
  return { columns: v.columns, cell: { w: v.cell.w, h: v.cell.h }, palette, body };
}

/**
 * Whether the engine draws the charts as this pane asks for them: a `cctop`
 * between #77 and #78 draws them too, but in dark only, and says no
 * `palettes`; its `query` refuses `--palette`. The wasm draws for it.
 */
export function drawsCharts(hello: { draws: readonly string[]; palettes: readonly string[] }): boolean {
  return hello.draws.includes('cells') && hello.palettes.includes('dark') && hello.palettes.includes('light');
}

/** One line of the engine's, or null when it is none the pane knows (a newer engine's). */
export function parseEngineLine(line: string): EngineMessage | null {
  let v: unknown;
  try {
    v = JSON.parse(line);
  } catch {
    return null;
  }
  if (!isObject(v)) return null;
  if (v.kind === 'hello') {
    if (typeof v.version !== 'string' || !Array.isArray(v.verbs)) return null;
    const words = (list: unknown): string[] => (Array.isArray(list) ? list.filter((x): x is string => typeof x === 'string') : []);
    return { kind: 'hello', version: v.version, verbs: words(v.verbs), draws: words(v.draws), palettes: words(v.palettes) };
  }
  if (v.kind === 'round') {
    if (!isNumber(v.seq) || !isNumber(v.ms) || !isObject(v.answers)) return null;
    const answers: QueryData = {};
    for (const [verb, answer] of Object.entries(v.answers)) if (isVerb(verb)) answers[verb] = answer;
    const errors: Partial<Record<QueryVerb, string>> = {};
    if (isObject(v.errors)) for (const [verb, error] of Object.entries(v.errors)) if (isVerb(verb)) errors[verb] = String(error);
    const answered = Array.isArray(v.answered) ? v.answered.filter(isVerb) : [];
    const drawnFor = drawnForOf(v.drawnFor);
    if (drawnFor === undefined) return { kind: 'round', seq: v.seq, ms: v.ms, answers, errors, answered };
    // A malformed picture is left out; null (a box gone) is kept.
    const pictures: Record<string, Drawn | null> = {};
    if (isObject(v.pictures)) {
      for (const [key, d] of Object.entries(v.pictures)) {
        if (d === null) pictures[key] = null;
        else {
          const drawn = drawnOf(d);
          if (drawn !== undefined) pictures[key] = drawn;
        }
      }
    }
    return { kind: 'round', seq: v.seq, ms: v.ms, answers, errors, answered, pictures, drawnFor };
  }
  if (v.kind === 'failed') {
    if (!isNumber(v.seq) || !isNumber(v.ms) || typeof v.error !== 'string') return null;
    return { kind: 'failed', seq: v.seq, ms: v.ms, error: v.error };
  }
  return null;
}

/** The want line, its keys in a fixed order. */
export function wantText(want: Want): string {
  const { verbs, maxTurns, busy, shown, columns, cell, frames, palette, body } = want;
  return `${JSON.stringify({ want: { verbs, maxTurns, busy, shown, columns, cell, frames, palette, body } })}\n`;
}

/** A poll: these verbs now (all wanted ones when null); `fresh` sends them in full. */
export function pollText(verbs: readonly QueryVerb[] | null, fresh: boolean): string {
  return `${JSON.stringify({ poll: { verbs, fresh } })}\n`;
}

/** Why the link went down: the binary has no `serve` (it exited or failed before hello), no hello came in time, or it exited after hello. */
export type DownWhy = 'no serve' | 'no hello' | 'exited';

export type LinkEvents = {
  message(m: EngineMessage): void;
  down(why: DownWhy, detail: string): void;
};

export type EngineLink = {
  /**
   * Opens `cctop serve` for `key`. Throws at once, before anything starts,
   * when `$.process` has no `open` (Claude Code before 2.1.337): the call is
   * then a TypeError. Every later failure is a `down` event.
   */
  start(key: string): void;
  /** Ends the child (closing the pane stops the engine); a stop is no failure. */
  stop(): Promise<void>;
  /** Sends a line, after every line sent before it; never awaited by a hook. */
  send(text: string): void;
  state(): 'off' | 'starting' | 'serving';
  key(): string | null;
};

const message = (err: unknown): string => (err instanceof Error ? err.message : String(err));

/** How much of the engine's stderr a failure names. */
const STDERR_TAIL = 2048;

/**
 * One `cctop serve` child and its read loop: one `await read` per piece,
 * never a wait inside a hook. A piece of a child that was stopped or replaced
 * is dropped.
 */
export function createEngineLink(children: Children, clock: { after(ms: number, fn: () => void): Timer }, log: (text: string) => void, events: LinkEvents): EngineLink {
  // Counts the starts and stops: a piece, answer or timer of an older one is dropped.
  let generation = 0;
  let token: unknown = null;
  let current: string | null = null;
  let status: 'off' | 'starting' | 'serving' = 'off';
  let helloTimer: Timer | null = null;
  let chain: Promise<void> = Promise.resolve();
  let sendFailed = false;

  const end = (): unknown => {
    const held = token;
    generation += 1;
    // The next engine's first send failure is logged again.
    sendFailed = false;
    token = null;
    current = null;
    status = 'off';
    helloTimer?.cancel();
    helloTimer = null;
    return held;
  };

  const close = (held: unknown): Promise<void> => (held === null ? Promise.resolve() : children.close({ token: held }).catch(() => undefined));

  const fail = (gen: number, why: DownWhy, detail: string): void => {
    if (gen !== generation) return;
    void close(end());
    events.down(why, detail);
  };

  const readLoop = async (gen: number, held: unknown): Promise<void> => {
    const lines = createLines();
    let stderr = '';
    for (;;) {
      let piece: Piece;
      try {
        piece = await children.read({ token: held });
      } catch (err) {
        fail(gen, status === 'serving' ? 'exited' : 'no serve', `read: ${message(err)}`);
        return;
      }
      if (gen !== generation) return;
      if ('exit' in piece) {
        const how = piece.exit.code !== null ? `exit ${piece.exit.code}` : `signal ${piece.exit.signal ?? '?'}`;
        const tail = stderr.trim();
        fail(gen, status === 'serving' ? 'exited' : 'no serve', tail === '' ? how : `${how}: ${tail}`);
        return;
      }
      // The pane never asks for bytes; a base64 piece is none of its lines.
      if (!('text' in piece)) continue;
      if (piece.stream === 'stderr') {
        stderr = (stderr + piece.text).slice(-STDERR_TAIL);
        continue;
      }
      for (const line of lines.push(piece.text)) {
        const m = parseEngineLine(line);
        if (m === null) continue;
        if (m.kind === 'hello') {
          status = 'serving';
          helloTimer?.cancel();
          helloTimer = null;
        }
        events.message(m);
        // A message's handler may have stopped or replaced the link.
        if (gen !== generation) return;
      }
    }
  };

  return {
    start(key) {
      void close(end());
      // Throws at once where there is no `open`: the caller polls.
      const opened = children.open({ argv: serveArgv(key) });
      const gen = generation;
      current = key;
      status = 'starting';
      helloTimer = clock.after(HELLO_TIMEOUT_MS, () => {
        if (gen === generation && status === 'starting') fail(gen, 'no hello', `no hello within ${HELLO_TIMEOUT_MS / 1000} s`);
      });
      chain = opened.then(
        (child) => {
          if (gen !== generation) {
            // Stopped before the open answered: the child goes at once.
            void close(child.token);
            return;
          }
          token = child.token;
          void readLoop(gen, child.token);
        },
        (err: unknown) => fail(gen, 'no serve', `open: ${message(err)}`),
      );
    },
    stop() {
      return close(end());
    },
    send(text) {
      if (status === 'off') return;
      const gen = generation;
      chain = chain
        .then(() => (gen === generation && token !== null ? children.send({ token, text }) : undefined))
        .catch((err: unknown) => {
          if (sendFailed) return;
          sendFailed = true;
          log(`cctop: engine send failed: ${message(err)}`);
        });
    },
    state: () => status,
    key: () => current,
  };
}
