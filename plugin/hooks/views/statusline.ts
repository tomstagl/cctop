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
const DIM = '\x1b[2m';
const UNDIM = '\x1b[22m';

/** The row's text (no escapes), or null when nothing needs attention. */
export function statusRow(summary: unknown): string | null {
  const parts: string[] = [];
  const exhaustion = at(summary, 'limits', 'exhaustion_ms');
  if (typeof exhaustion === 'number' && Number.isFinite(exhaustion)) parts.push(`5h full in ${formatAgo(exhaustion)}`);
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
  const lines = text === null || text === '' ? 0 : text.split('\n').length;
  if (maxRows <= lines) return null;
  const dimmed = `${DIM}${row}${UNDIM}`;
  return lines === 0 ? dimmed : `${text}\n${dimmed}`;
}
