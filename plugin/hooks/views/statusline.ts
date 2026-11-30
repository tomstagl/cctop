// The status row (POC 4, `StatusLine`): one short dim row under the
// person's own status line, only when something needs attention — the 5h
// window filling before its reset, or the cache gone cold or about to.
// Never a `tail`: a status line that pads to the full width (the person's
// own does) leaves no room for one. The person's text is never changed:
// the row is appended after it. The pane hook decides when it shows at all
// (`surfacesOn`); this file is what it says.
import { at, formatAgo, formatTokensTui, measured } from './format';

/** Below this much cache time left the row says so. */
export const CACHE_WARN_MS = 300_000;
// Any style the person's line left open is reset first, then the row is dim.
const DIM = '\x1b[0m\x1b[2m';
const UNDIM = '\x1b[22m';

/**
 * When the 5h window fills (epoch ms), only if that is before its reset:
 * `limits.exhaustion_ms` is a measured epoch (src/query.rs) that cctop also
 * sets when the window would fill only after the reset (src/coach.rs says
 * "after the reset" then). Null when it does not fill first, or is unknown.
 */
export function exhaustionBeforeReset(summary: unknown): number | null {
  const ex = measured(summary, 'limits', 'exhaustion_ms');
  if (ex === null) return null;
  const reset = at(summary, 'limits', 'five_hour_resets_at_ms');
  return typeof reset === 'number' && ex.value >= reset ? null : ex.value;
}

/** The row's text (no escapes) as of `now`, or null when nothing needs attention. */
export function statusRow(summary: unknown, now: number): string | null {
  const parts: string[] = [];
  const full = exhaustionBeforeReset(summary);
  if (full !== null) parts.push(`5h full in ${formatAgo(full - now)}`);
  if (at(summary, 'cache', 'warm', 'value') === false) {
    const tokens = measured(summary, 'cache', 'recache_tokens_if_cold');
    parts.push(tokens === null ? 'cache cold' : `cache cold, next turn re-writes ${formatTokensTui(tokens.value)}`);
  } else {
    const left = measured(summary, 'cache', 'expires_in');
    if (left !== null && left.value < CACHE_WARN_MS) parts.push(`cache ${formatAgo(left.value)} left`);
  }
  return parts.length === 0 ? null : `cctop  ${parts.join(' · ')}`;
}

/**
 * The person's `text` with the row appended, dim, on a line of its own;
 * the row alone when there is no text; null when `maxRows` leaves no room
 * under the person's lines (then the line passes unchanged).
 */
export function withStatusRow(text: string | null, row: string, maxRows: number): string | null {
  // A command's output usually ends in a newline: that is not a blank line.
  const mine = (text ?? '').replace(/\n+$/, '');
  const lines = mine === '' ? 0 : mine.split('\n').length;
  if (maxRows <= lines) return null;
  const dimmed = `${DIM}${row}${UNDIM}`;
  return lines === 0 ? dimmed : `${mine}\n${dimmed}`;
}
