import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { RenderElement } from 'claude-code';
import { width } from '../../plugin/hooks/cells';
import { advisorPageOf, renderAdvisorPage } from '../../plugin/hooks/views/advisor-page';
import { agentsPageOf, renderAgentsPage } from '../../plugin/hooks/views/agents-page';
import { eventsPageOf, renderEventsPage } from '../../plugin/hooks/views/events-page';
import { filesPageOf, renderFilesPage } from '../../plugin/hooks/views/files-page';
import { renderToolsPage, toolsPageOf } from '../../plugin/hooks/views/tools-page';
import { fakeElements } from './harness';
import { renderToText } from './render';
import { fixture } from './fixture';

// Double-width names (#111): the pages the TUI drew in src/ui/wide.rs, drawn
// by the pane. Without `actions` the pane adds no button and no `›`.
const el = fakeElements(new Map());
const input = { el, palette: 'dark' as const };
const DRAW: Record<string, (page: unknown, columns: number) => RenderElement> = {
  files: (p, w) => renderFilesPage(filesPageOf(p)!, w, input),
  tools: (p, w) => renderToolsPage(toolsPageOf(p)!, w, input),
  events: (p, w) => renderEventsPage(eventsPageOf(p)!, w, input),
  agents: (p, w) => renderAgentsPage(agentsPageOf(p)!, w, input),
  advisor: (p, w) => renderAdvisorPage(advisorPageOf(p)!, w, input),
};

test('pages with double-width names have the rows of the TUI', () => {
  const all = fixture<Record<string, { page: unknown; rows: Record<string, string[]> }>>('wide-rows');
  // The Overview needs its pictures: overview-page.test.ts draws it.
  const pages = Object.fromEntries(Object.entries(all).filter(([name]) => !name.startsWith('overview ')));
  assert.deepEqual(Object.keys(pages).sort(), Object.keys(DRAW).sort());
  let wide = 0;
  for (const [name, { page, rows }] of Object.entries(pages)) {
    for (const [columns, want] of Object.entries(rows)) {
      const got = renderToText(DRAW[name]!(page, Number(columns)), Number(columns));
      while (got.at(-1) === '') got.pop();
      assert.deepEqual(got, want, `${name} at ${columns}`);
      for (const row of got) {
        assert.ok(width(row) < Number(columns), `${name} at ${columns}: ${row}`);
        if (width(row) > [...row].length) wide += 1;
      }
    }
  }
  assert.ok(wide > 50, String(wide));
});
