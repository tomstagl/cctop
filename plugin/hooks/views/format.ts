// Shared by the views: the shape `cctop query` gives every number (a value
// with its unit, metric id and `approx` flag, or a `{ source: "missing" }`
// object), accessors that read one out of the untyped query JSON, and the
// number and time formats the TUI uses (src/ui/fmt.rs) so both draw the same
// text.
import { formatCountdown, formatTokens, turnRunning, type Model } from '../model';

/** A measured number as `cctop query` reports it. */
export type Measured = { value: number; unit: string; metric_id: string; approx: boolean };

/** What a view draws for a figure it has no source for. */
export const DASH = '—';

function isRecord(x: unknown): x is Record<string, unknown> {
  return x !== null && typeof x === 'object' && !Array.isArray(x);
}

/** `obj.a.b.c` of an unknown JSON value; undefined at the first miss. */
export function at(obj: unknown, ...path: string[]): unknown {
  let cur = obj;
  for (const key of path) {
    if (!isRecord(cur)) return undefined;
    cur = cur[key];
  }
  return cur;
}

/** The measured number at `path`; null when absent, `missing` or malformed. */
export function measured(obj: unknown, ...path: string[]): Measured | null {
  const v = at(obj, ...path);
  if (!isRecord(v) || typeof v.value !== 'number' || !Number.isFinite(v.value)) return null;
  return {
    value: v.value,
    unit: typeof v.unit === 'string' ? v.unit : '',
    metric_id: typeof v.metric_id === 'string' ? v.metric_id : '',
    approx: v.approx === true,
  };
}

/** Whether the value at `path` is a `{ source: "missing" }` object. */
export function isMissing(obj: unknown, ...path: string[]): boolean {
  return at(obj, ...path, 'source') === 'missing';
}

/** The non-empty string at `path`, else null. */
export function stringAt(obj: unknown, ...path: string[]): string | null {
  const v = at(obj, ...path);
  return typeof v === 'string' && v !== '' ? v : null;
}

/** `≈` before an estimate, as the TUI marks `approx: true`. */
export function mark(text: string, approx: boolean): string {
  return approx ? `≈${text}` : text;
}

/** A measured token count, marked when estimated; `—` when absent. */
export function tokensOf(m: Measured | null): string {
  return m === null ? DASH : mark(formatTokens(Math.round(m.value)), m.approx);
}

/** Milliseconds as the TUI's fmt::duration_ms: `0:48`, `2:31`, `1h 12m`, `4d 03h`. */
export function formatDuration(ms: number): string {
  const s = Math.floor(Math.max(0, ms) / 1000);
  const two = (n: number) => String(n).padStart(2, '0');
  if (s < 3600) return `${Math.floor(s / 60)}:${two(s % 60)}`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ${two(Math.floor((s % 3600) / 60))}m`;
  return `${Math.floor(s / 86400)}d ${two(Math.floor((s % 86400) / 3600))}h`;
}

/** Milliseconds as the TUI's fmt::short_ms: `123ms`, `1.6s`, then duration_ms. */
export function formatShortMs(ms: number): string {
  if (ms < 1000) return `${Math.round(Math.max(0, ms))}ms`;
  if (ms < 60_000) return `${(ms / 1000).toFixed(1)}s`;
  return formatDuration(ms);
}

/** Bytes as the TUI's fmt::bytes: `1.2 GB`, `41 MB`, `512 kB`. */
export function formatBytes(b: number): string {
  if (b >= 1 << 30) return `${(b / (1 << 30)).toFixed(1)} GB`;
  if (b >= 1 << 20) return `${Math.floor(b / (1 << 20))} MB`;
  return `${Math.floor(b / 1024)} kB`;
}

/** Dollars as the TUI's fmt::usd: `$4.37`, `$12.5`, `$137`, `$0.004`. */
export function formatUsd(v: number): string {
  if (v >= 100) return `$${rustFixed(v, 0)}`;
  if (v >= 10) return `$${rustFixed(v, 1)}`;
  if (v >= 0.01) return `$${rustFixed(v, 2)}`;
  return `$${rustFixed(v, 3)}`;
}

/**
 * `v` to `d` decimals as Rust's `{:.d}` prints it. Both round the exact
 * binary value, so only an exact tie differs: JS takes the larger, Rust the
 * even one. A tie is read off the exact digits (`toFixed(100)` is exact for
 * every value the pane prints), never off `v * 10 ** d`, whose own rounding
 * makes false ties (1.05 is a hair above, 1.15 a hair below).
 */
export function rustFixed(v: number, d: number): string {
  if (!Number.isFinite(v) || Math.abs(v) >= 1e21) return v.toFixed(d);
  const exact = Math.abs(v).toFixed(100);
  const dot = exact.indexOf('.');
  const tail = exact.slice(dot + 1 + d);
  if (!/^50*$/.test(tail)) return v.toFixed(d);
  // An exact tie: the digits kept, plus one step only when the last is odd.
  const kept = d === 0 ? exact.slice(0, dot) : exact.slice(0, dot + 1 + d);
  const sign = v < 0 ? '-' : '';
  if (Number(kept[kept.length - 1]) % 2 === 0) return sign + kept;
  const step = 10 ** -d;
  return (Number(sign + kept) + (v < 0 ? -step : step)).toFixed(d);
}

/** Tokens as the TUI's fmt::tokens (a whole count): `812`, `4.8k`, `42k`, `1.00M`. */
export function formatTokensTui(n: number): string {
  const t = Math.max(0, Math.floor(n));
  if (t <= 999) return String(t);
  if (t <= 9_999) return `${rustFixed(t / 1e3, 1)}k`;
  if (t <= 999_999) return `${Math.floor(t / 1000)}k`;
  return `${rustFixed(t / 1e6, 2)}M`;
}

/** An age as the coach's `ago` (src/coach.rs): `42s`, `3m`, `1h05`. */
export function formatAgo(ms: number): string {
  const s = Math.floor(Math.max(0, ms) / 1000);
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m`;
  return `${Math.floor(s / 3600)}h${String(Math.floor((s % 3600) / 60)).padStart(2, '0')}`;
}

/**
 * How the pane prints an age it computes itself, as src/clock.rs's `Ages`:
 * whole minutes while the shown clock moves by the minute, so no text shows
 * seconds that stand still for a minute; seconds otherwise.
 */
export type Ages = { minutes: boolean };
export const SECONDS: Ages = { minutes: false };
export const MINUTES: Ages = { minutes: true };

// Under an hour by the minute: `<1m`, `4m`; null for every other case, which
// the seconds form prints (from an hour on it shows whole minutes already).
function inMinutes(a: Ages, ms: number): string | null {
  const s = Math.floor(Math.max(0, ms) / 1000);
  if (!a.minutes || s >= 3600) return null;
  return s < 60 ? '<1m' : `${Math.floor(s / 60)}m`;
}

/** `formatAgo`'s form: `8s`, `41m`, `2h10`; `<1m`, `4m` by the minute. */
export function ageAgo(a: Ages, ms: number): string {
  return inMinutes(a, ms) ?? formatAgo(ms);
}

/** `formatDuration`'s form: `0:48`, `2h 10m`; `<1m`, `4m` by the minute. */
export function ageLong(a: Ages, ms: number): string {
  return inMinutes(a, ms) ?? formatDuration(ms);
}

/** `formatCountdown`'s form: `30s`, `45m`, `2h 30m`, `now`; `<1m` under a minute by the minute. */
export function ageCountdown(a: Ages, ms: number): string {
  if (ms > 0 && a.minutes && ms < 60_000) return '<1m';
  return formatCountdown(ms);
}

// The clock the last summary answer was printed by (`summary.clock`, #72):
// its time and step, when the step is a number.
function answerClock(model: Model): { now: number; step: number } | null {
  const now = at(model.query.summary, 'clock', 'now_ms');
  const step = at(model.query.summary, 'clock', 'step_ms');
  return typeof now === 'number' && typeof step === 'number' ? { now, step } : null;
}

// The answer's clock moves by the minute and no main turn is busy. A turn
// waiting on the person is not busy, as in src/clock.rs `busy()`.
function byTheMinute(model: Model): { now: number } | null {
  const clock = answerClock(model);
  const busy = turnRunning(model) && model.turn.state === 'busy';
  return clock !== null && clock.step >= 60_000 && !busy ? clock : null;
}

/** The unit of the ages the pane computes: the answer's (minutes while idle or waiting), seconds while busy. */
export function agesOf(model: Model): Ages {
  return byTheMinute(model) === null ? SECONDS : MINUTES;
}

/**
 * The time the pane's own ages are counted to: the answer's shown clock
 * while it moves by the minute (so they step with the answer's texts), else
 * the render's own `now`.
 */
export function shownClock(model: Model, now: number): number {
  return byTheMinute(model)?.now ?? now;
}
