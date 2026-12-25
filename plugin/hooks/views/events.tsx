// The Events view: the page of events-page.tsx (#92), and behind a press of it
// the log: the newest of `cctop query events` as `HH:MM:SS kind
// text`, oldest first so the newest is at the bottom, the kind coloured as
// the TUI does (tool ok, hook/agent accent, api crit, the rest warn).
import type { RenderElement } from 'claude-code';
import { EVENT_ROWS, failedBeforeAnswer, isSupported, type Model } from '../model';
import { backRow, pressRow } from './band';
import { dim } from './frame';
import type { CoachElements } from './coach';
import { eventsPageOf, renderEventsPage } from './events-page';
import { at, stringAt } from './format';
import { NEEDS_BINARY, type Color, type ViewElements } from './overview';
import { MAX_ROWS, bodyWidth, line, panel, row, type Cell, type FrameRow } from './table';

export { EVENT_ROWS };
const W = { clock: 8, kind: 7 };

const KIND_COLOR: Record<string, Color> = {
  tool: 'green',
  hook: 'cyan',
  agent: 'cyan',
  perm: 'yellow',
  note: 'yellow',
  compact: 'yellow',
  away: 'yellow',
  api: 'red',
};

/** The UTC wall clock of a millisecond timestamp, as the TUI's events panel shows it. */
export function clock(atMs: number): string {
  const s = ((Math.floor(atMs / 1000) % 86_400) + 86_400) % 86_400;
  const two = (n: number) => String(n).padStart(2, '0');
  return `${two(Math.floor(s / 3600))}:${two(Math.floor((s % 3600) / 60))}:${two(s % 60)}`;
}

function eventCells(e: unknown): Cell[] {
  const atMs = at(e, 'at_ms');
  const kind = stringAt(e, 'kind') ?? '';
  return [
    { text: typeof atMs === 'number' ? clock(atMs) : '', width: W.clock, dim: true },
    { text: kind, width: W.kind, color: KIND_COLOR[kind] },
    { text: stringAt(e, 'text') ?? '' },
  ];
}

export type EventsActions = {
  /** Puts `text` in an empty prompt box; never sends it. */
  fill(text: string): void;
  /** The log behind the page; and back. */
  show(body: 'page' | 'log'): void;
  /** Fifty more of the log. */
  earlier(): void;
};

/** What the pane hands the view: the elements with a Button, what a press does, and the rows it has where it knows. */
export type EventsRoom = { el: CoachElements; actions: EventsActions; height?: number };

/** The events the log has, and what stands above them while it leaves some out: a press for earlier ones, up to the frame's rows. */
function logOf(all: unknown[], wanted: number): { events: unknown[]; first: FrameRow[]; more: string | null } {
  const most = all.length <= MAX_ROWS ? MAX_ROWS : MAX_ROWS - 1;
  const shown = Math.min(all.length, wanted, most);
  const left = all.length - shown;
  const events = all.slice(all.length - shown);
  if (left === 0) return { events, first: [], more: null };
  if (shown === most) return { events, first: [line(`the newest ${shown} of ${all.length}; cctop run has them all`)], more: null };
  return { events, first: [], more: `${Math.min(EVENT_ROWS, left, most - shown)} of ${left} earlier events` };
}

export function renderEvents(model: Model, el: ViewElements, columns: number, room?: EventsRoom): RenderElement {
  const all = Array.isArray(model.query.events) ? model.query.events : [];
  const failed = failedBeforeAnswer(model, 'events');
  const p = { hotkey: '8', title: 'Events', summary: model.binary === 'missing' || failed !== null ? undefined : String(all.length) };
  if (model.binary === 'missing') return panel(p, [line(NEEDS_BINARY)], columns, el);
  if (failed !== null) return panel(p, [line(failed)], columns, el);
  // The answer of a `cctop` that has since been replaced by an older one is no page of it.
  const page = isSupported(model, 'events-page') ? eventsPageOf(model.query['events-page']) : null;
  if (page !== null && model.eventsBody === 'page') {
    return renderEventsPage(page, columns, {
      el: room?.el ?? el,
      palette: model.palette,
      filled: model.coachFilled,
      isMono: model.charts?.env.noColor === true,
      ...(room === undefined ? {} : { actions: { fill: room.actions.fill, log: () => room.actions.show('log') }, ...(room.height === undefined ? {} : { height: room.height }) }),
    });
  }
  const inner = bodyWidth(columns);
  const framed = (events: unknown[], first: FrameRow[] = []): RenderElement => panel(p, events.length === 0 ? [line('no events yet')] : [...first, ...events.map((e) => row(eventCells(e), inner))], columns, el);
  if (page === null || room === undefined) return framed(all.slice(-EVENT_ROWS));
  const { events, first, more } = logOf(all, model.eventRows);
  const { Box } = el;
  return (
    <Box flexDirection="column">
      {backRow('every event', 'events', columns, el, 'rule_events', { Button: room.el.Button, id: 'events-page-back', onPress: () => room.actions.show('page') })}
      {more === null ? null : <Box key="events-earlier-row">{pressRow([dim(more)], columns, model.palette, room.el, 'events-earlier', room.actions.earlier)}</Box>}
      {framed(events, first)}
    </Box>
  );
}
