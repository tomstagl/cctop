// The Files view: the page of files-page.tsx (#91), and behind a press of one
// of its counted lines, or from a `cctop` that sends no page, every file:
// blast radius and wasted re-reads. One row per file from
// `cctop query files` (newest touch first): the path (its tail kept when
// cut), touches as `R×n E×n W×n`, lines added and removed when git knows
// them, and a `re-read ⚠` marker on a file read again without a change.
import type { RenderElement } from 'claude-code';
import { failedBeforeAnswer, isSupported, type Model } from '../model';
import { DASH, at, measured, stringAt } from './format';
import { backRow } from './band';
import type { CoachElements } from './coach';
import { filesPageOf, renderFilesPage, type FilesActions } from './files-page';
import { NEEDS_BINARY, type ViewElements } from './overview';
import { MAX_ROWS, bodyWidth, line, panel, row, type Cell, type FrameRow } from './table';

const W = { touches: 13, lines: 5, reread: 9 };
const REREAD = 're-read ⚠';

function count(obj: unknown, key: string): number {
  const v = at(obj, key);
  return typeof v === 'number' ? v : 0;
}

/** `R×1 E×2 W×1`: the touch counts by kind, as the TUI writes them. */
export function touches(f: unknown): string {
  const parts: string[] = [];
  for (const [key, mark] of [
    ['reads', 'R'],
    ['edits', 'E'],
    ['writes', 'W'],
  ] as const) {
    const n = count(f, key);
    if (n > 0) parts.push(`${mark}×${n}`);
  }
  return parts.join(' ');
}

function fileCells(f: unknown): Cell[] {
  const added = measured(f, 'lines_added');
  const removed = measured(f, 'lines_removed');
  const diff = added !== null && removed !== null;
  return [
    { text: stringAt(f, 'path') ?? DASH, tail: true },
    { text: touches(f), width: W.touches, key: 'file_touches' },
    { text: diff ? `+${added.value}` : DASH, width: W.lines, color: diff ? 'green' : undefined, dim: !diff, key: 'file_lines' },
    { text: diff ? `−${removed.value}` : '', width: W.lines, color: 'red', key: 'file_lines' },
    { text: at(f, 'reread_warning') === true ? REREAD : '', width: W.reread, color: 'yellow', key: 'file_rereads' },
  ];
}

const HEADER: Cell[] = [
  { text: 'FILE', dim: true },
  { text: 'TOUCHES', width: W.touches, dim: true },
  { text: '+', width: W.lines, dim: true },
  { text: '−', width: W.lines, dim: true },
  { text: '', width: W.reread },
];

/** What the pane hands the view: the elements with a Button, what a press does, and the rows it has where it knows. */
export type FilesRoom = { el: CoachElements; actions: FilesActions; height?: number };

export function renderFiles(model: Model, el: ViewElements, columns: number, room?: FilesRoom): RenderElement {
  const all = Array.isArray(model.query.files) ? model.query.files : [];
  const failed = failedBeforeAnswer(model, 'files');
  const p = { hotkey: '7', title: 'Files', summary: model.binary === 'missing' || failed !== null ? undefined : `${all.length} touched` };
  if (model.binary === 'missing') return panel(p, [line(NEEDS_BINARY, { key: 'file_touches' })], columns, el);
  if (failed !== null) return panel(p, [line(failed, { key: 'file_touches' })], columns, el);
  // The answer of a `cctop` that has since been replaced by an older one is no page of it.
  const page = isSupported(model, 'files-page') ? filesPageOf(model.query['files-page']) : null;
  if (page !== null && model.filesBody === 'page') {
    return renderFilesPage(page, columns, {
      el: room?.el ?? el,
      palette: model.palette,
      filled: model.coachFilled,
      isMono: model.charts?.env.noColor === true,
      ...(room === undefined ? {} : { actions: room.actions, ...(room.height === undefined ? {} : { height: room.height }) }),
    });
  }
  const inner = bodyWidth(columns);
  // The header is a row too, and so is the line that says what was cut.
  const files = all.slice(0, all.length < MAX_ROWS ? all.length : MAX_ROWS - 2);
  const rows: FrameRow[] = [row(HEADER, inner)];
  if (files.length === 0) rows.push(line('no files touched yet'));
  for (const f of files) rows.push(row(fileCells(f), inner, 'file_touches'));
  if (files.length < all.length) rows.push(line(`${all.length - files.length} more files: cctop query files`));
  const table = panel(p, rows, columns, el);
  if (page === null || room === undefined) return table;
  const { Box } = el;
  return (
    <Box flexDirection="column">
      {backRow('every file', 'files', columns, el, 'rule_files', { Button: room.el.Button, id: 'files-back', onPress: room.actions.page })}
      {table}
    </Box>
  );
}
