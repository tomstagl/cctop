// The view dispatcher: `model.view` picks which view draws the pane. Inline
// placement (the classic renderer's few rows above the prompt) always draws
// the Overview's short form, whatever view is selected.
import type { RenderElement } from 'claude-code';
import type { Model, Placement } from '../model';
import { renderAdvisor } from './advisor';
import type { AdvisorActions } from './advisor-page';
import { renderCoach, type CoachActions, type CoachElements } from './coach';
import { renderAgents, type AgentsActions } from './agents';
import { renderEvents, type EventsActions } from './events';
import { renderFiles } from './files';
import type { FilesActions } from './files-page';
import { renderOverview, type OverviewActions, type OverviewCharts, type ViewElements } from './overview';
import { renderTools } from './tools';
import type { ToolsActions } from './tools-page';

/** What the pane hands the views that press: the Button element and the closures over `$`. */
export type ViewActions = { el: CoachElements; coach: CoachActions; overview: OverviewActions; agents: Omit<AgentsActions, 'el' | 'height'>; files: FilesActions; tools: ToolsActions; events: EventsActions; advisor: AdvisorActions; charts?: OverviewCharts; height?: number };

export function renderView(
  model: Model,
  el: ViewElements,
  columns: number,
  placement: Placement,
  now: number,
  actions?: ViewActions,
): RenderElement {
  if (placement !== 'dock') return renderOverview(model, el, columns, placement, now);
  switch (model.view) {
    case 'coach':
      return actions === undefined ? renderOverview(model, el, columns, placement, now) : renderCoach(model, actions.el, columns, actions.coach, now, { ...(actions.charts ? { charts: actions.charts } : {}), ...(actions.height === undefined ? {} : { height: actions.height }) });
    case 'tools':
      return renderTools(model, el, columns, now, actions === undefined ? undefined : { el: actions.el, actions: actions.tools, ...(actions.height === undefined ? {} : { height: actions.height }) });
    case 'agents':
      return renderAgents(model, el, columns, now, actions === undefined ? undefined : { el: actions.el, ...actions.agents, ...(actions.height === undefined ? {} : { height: actions.height }) });
    case 'files':
      return renderFiles(model, el, columns, actions === undefined ? undefined : { el: actions.el, actions: actions.files, ...(actions.height === undefined ? {} : { height: actions.height }) });
    case 'events':
      return renderEvents(model, el, columns, actions === undefined ? undefined : { el: actions.el, actions: actions.events, ...(actions.height === undefined ? {} : { height: actions.height }) });
    case 'advisor':
      return renderAdvisor(model, el, columns, actions === undefined ? undefined : { el: actions.el, actions: actions.advisor, ...(actions.height === undefined ? {} : { height: actions.height }) });
    case 'overview':
      return renderOverview(model, el, columns, placement, now, actions === undefined ? undefined : { el: actions.el, actions: actions.overview, ...(actions.charts ? { charts: actions.charts } : {}) });
  }
}
