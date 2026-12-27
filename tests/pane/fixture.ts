import { readFileSync } from 'node:fs';
import { join } from 'node:path';

// The compiled tests run from .test-build/tests/pane; the JSON stays in
// tests/pane/fixtures (tsc copies nothing but sources).
const dir = join(__dirname, '..', '..', '..', 'tests', 'pane', 'fixtures');

export const QUERY_FIXTURES = ['summary', 'dashboard', 'overview', 'coach', 'tools-page', 'tools', 'files-page', 'files', 'agents-page', 'agents', 'advisor-page', 'advice', 'events-page', 'events', 'agents-c', 'dashboard-b', 'dashboard-c', 'agents-d', 'dashboard-d', 'summary-d', 'agents-w', 'dashboard-w', 'dashboard-wlive'] as const;

export function fixture<T = unknown>(name: string): T {
  return JSON.parse(readFileSync(join(dir, `${name}.json`), 'utf8')) as T;
}

/** An overview fixture as a `cctop` before the Overview page (#79) answers it: the pane then draws the overview it drew before. */
export function older<T = unknown>(name: string): T {
  const { page: _page, ...rest } = fixture<Record<string, unknown>>(name);
  return rest as T;
}
