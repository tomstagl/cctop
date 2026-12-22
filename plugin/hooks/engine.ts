// The pane's side of `cctop serve` (#76, docs/serve.md): one process per open
// pane, held open with `$.process.open`, that loads the session once and
// writes one JSON line when an answer changed. This file holds the line
// splitter, the message parser and the text of what the pane sends. What the
// pane sends is raised as `process.spawn` where other mods can see it, so it
// is verbs, numbers and booleans only: never session text.
import { QUERY_VERBS, type QueryData, type QueryVerb } from './model';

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

/** What the pane wants answered, and how often (busy) and whether at all (shown). */
export type Want = { verbs: readonly QueryVerb[]; maxTurns: number | null; busy: boolean; shown: boolean };

export type EngineMessage =
  | { kind: 'hello'; version: string; verbs: string[] }
  | { kind: 'round'; seq: number; ms: number; answers: QueryData; errors: Partial<Record<QueryVerb, string>>; answered: QueryVerb[] }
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
    return { kind: 'hello', version: v.version, verbs: v.verbs.filter((x): x is string => typeof x === 'string') };
  }
  if (v.kind === 'round') {
    if (!isNumber(v.seq) || !isNumber(v.ms) || !isObject(v.answers)) return null;
    const answers: QueryData = {};
    for (const [verb, answer] of Object.entries(v.answers)) if (isVerb(verb)) answers[verb] = answer;
    const errors: Partial<Record<QueryVerb, string>> = {};
    if (isObject(v.errors)) for (const [verb, error] of Object.entries(v.errors)) if (isVerb(verb)) errors[verb] = String(error);
    const answered = Array.isArray(v.answered) ? v.answered.filter(isVerb) : [];
    return { kind: 'round', seq: v.seq, ms: v.ms, answers, errors, answered };
  }
  if (v.kind === 'failed') {
    if (!isNumber(v.seq) || !isNumber(v.ms) || typeof v.error !== 'string') return null;
    return { kind: 'failed', seq: v.seq, ms: v.ms, error: v.error };
  }
  return null;
}

/** The want line, its keys in a fixed order. */
export function wantText(want: Want): string {
  return `${JSON.stringify({ want: { verbs: want.verbs, maxTurns: want.maxTurns, busy: want.busy, shown: want.shown } })}\n`;
}

/** A poll: these verbs now (all wanted ones when null); `fresh` sends them in full. */
export function pollText(verbs: readonly QueryVerb[] | null, fresh: boolean): string {
  return `${JSON.stringify({ poll: { verbs, fresh } })}\n`;
}
