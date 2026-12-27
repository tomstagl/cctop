// Picture or cells (US-006 of the mod-pane PRD), and the wrapper over
// charts.wasm. Pure: nothing here touches `$`. pane.tsx compiles the wasm
// (the validator wants the literal there), reads the environment, and hands
// both in.

/** How the pane draws a chart: a PNG `Image`, or a `Raster` of cells. */
export type ChartsMode = 'image' | 'cells';

/** A probe blit of an `Image`: not tried yet, drawn, or refused because the terminal draws its alt. */
export type Probe = 'unknown' | 'ok' | 'denied';

/** The background the charts sit on. */
export type Palette = 'dark' | 'light';

/**
 * Claude Code's `theme` value as a side: any `light…` is light. `auto` says
 * only "auto", not what it became, so it is dark, like anything else.
 */
export function paletteOf(theme: unknown): Palette {
  return typeof theme === 'string' && theme.startsWith('light') ? 'light' : 'dark';
}

/** What the decision reads of the environment; every field is absent when the variable is unset. */
export type ChartsEnv = {
  /** `CCTOP_PANE_CHARTS`: `image` | `cells` | `auto`. */
  override?: string;
  /** `[pane] charts` from `cctop query config`: the same words. */
  config?: string;
  /** `TERM_PROGRAM`. */
  termProgram?: string;
  /** `TERM` (ssh forwards it, so it names kitty and Ghostty over SSH too). */
  term?: string;
  /** `KITTY_WINDOW_ID` is set. */
  kitty?: boolean;
  /** `TMUX` is set: pictures pass through tmux only when it allows them, which the probe finds out. */
  tmux?: boolean;
  /** `ZELLIJ` is set. */
  zellij?: boolean;
  /** `STY` is set (GNU screen). */
  screen?: boolean;
  /** `NO_COLOR` is set: Claude Code prints no colours, so nothing may be told by one. */
  noColor?: boolean;
};

/** Which step of the decision spoke. */
export type ChartsWhy = 'override' | 'config' | 'multiplexer' | 'terminal' | 'unknown' | 'probe' | 'wasm';

export type ChartsChoice = { mode: ChartsMode; why: ChartsWhy };

// iTerm2 could draw pictures; its cells are the default since #78, and
// `CCTOP_PANE_CHARTS=image` brings the pictures back.
const CELL_TERMINALS = ['Apple_Terminal', 'vscode', 'iTerm.app'];

const forced = (v: string | undefined): ChartsMode | null => (v === 'image' || v === 'cells' ? v : null);

// TERM is set by the terminal that runs, for its own children: it names that
// terminal, also over SSH. KITTY_WINDOW_ID is inherited from a parent shell
// (`zed .` from kitty), so it counts only where no TERM_PROGRAM names
// another terminal, nor a TERM of a terminal's own (`alacritty &` from
// kitty); kitty sets no TERM_PROGRAM of its own.
const pictureTerm = (env: ChartsEnv): boolean => env.term === 'xterm-kitty' || env.term === 'xterm-ghostty';
const OTHER_TERMS = ['alacritty', 'foot', 'wezterm'];
const kittyByVariable = (env: ChartsEnv): boolean =>
  env.kitty === true && (env.termProgram === undefined || env.termProgram === 'kitty') && !(env.term !== undefined && OTHER_TERMS.includes(env.term));

/**
 * An allowlist (#74): pictures only where the terminal is known to show
 * them, cells everywhere else, from the first frame. The order:
 * `CCTOP_PANE_CHARTS`, then `[pane] charts` (anything but `image`/`cells`
 * passes on); zellij and screen, which pass the outer terminal's variables
 * on, are cells; tmux is cells unless kitty is outside (tmux rewrites
 * `TERM_PROGRAM`, so nothing else is recognised there), and there a denied
 * probe has the last word; then the terminal that runs, by what it sets for
 * its own children: `TERM=xterm-kitty` or `xterm-ghostty` (also over SSH),
 * pictures; Terminal.app, VS Code and iTerm2, cells; kitty's variable only where no
 * `TERM_PROGRAM` names another terminal (it is inherited from a parent
 * shell, as in `code .` or `zed .` from kitty); `TERM_PROGRAM=ghostty`,
 * pictures; and everything else cells, with nothing tried.
 */
export function chartsChoice(env: ChartsEnv, probe: Probe): ChartsChoice {
  const byOverride = forced(env.override);
  if (byOverride) return { mode: byOverride, why: 'override' };
  const byConfig = forced(env.config);
  if (byConfig) return { mode: byConfig, why: 'config' };
  if (env.zellij === true || env.screen === true) return { mode: 'cells', why: 'multiplexer' };
  if (env.tmux === true) {
    if (env.kitty !== true) return { mode: 'cells', why: 'multiplexer' };
    return probe === 'denied' ? { mode: 'cells', why: 'probe' } : { mode: 'image', why: 'terminal' };
  }
  if (pictureTerm(env)) return { mode: 'image', why: 'terminal' };
  if (env.termProgram !== undefined && CELL_TERMINALS.includes(env.termProgram)) return { mode: 'cells', why: 'terminal' };
  if (kittyByVariable(env) || env.termProgram === 'ghostty') return { mode: 'image', why: 'terminal' };
  return { mode: 'cells', why: 'unknown' };
}

export function decideCharts(env: ChartsEnv, probe: Probe): ChartsMode {
  return chartsChoice(env, probe).mode;
}

/** The probe's own `Image`: one cell at the bottom of the docked pane, never a chart. */
export const PROBE_KEY = 'cctop-probe';

/** A fully transparent 1 × 1 px PNG: what the probe draws and blits (92 bytes of base64). */
export const PROBE_PNG = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAC0lEQVR42mNgAAIAAAUAAen63NgAAAAASUVORK5CYII=';

/** What `$.ui.blit` answered, as far as the probe reads it. */
export type BlitAnswer = { deny?: string; fix?: string };

/**
 * What a probe blit says of the terminal: a taken source, pictures; a deny
 * that names the alt (or tmux's passthrough code), the terminal draws the
 * alt there, so cells. Any other deny — not mounted yet, another size, a bad
 * source, `no-surface` — says nothing of the terminal: still unknown, and the
 * next draw tries again.
 */
export function probeOf(answer: BlitAnswer): Probe {
  if (answer.deny === undefined) return 'ok';
  if (answer.fix === 'tmux-passthrough' || /\balt\b|placeholder/i.test(answer.deny)) return 'denied';
  return 'unknown';
}

/** Whether the wasm is there: not tried, loaded, or failed to compile or instantiate. */
export type WasmState = 'pending' | 'ok' | 'failed';

/** Everything the pane keeps of the decision, and what the marker's `charts` says. */
export type ChartsInfo = {
  env: ChartsEnv;
  probe: Probe;
  wasm: WasmState;
  /** `tmux-passthrough` when the probe's denial said tmux holds pictures back. */
  fix?: string;
};

/** The decision for what the pane knows: a wasm that failed leaves only the query's cells. */
export function chartsDecision(info: ChartsInfo): ChartsChoice {
  if (info.wasm === 'failed') return { mode: 'cells', why: 'wasm' };
  return chartsChoice(info.env, info.probe);
}

/**
 * Whether the pane still asks the terminal: only pictures inside tmux, which
 * may hold them back (no passthrough), and only until the answer is in.
 * Outside tmux every picture terminal is a known one, so nothing is probed.
 */
export function needsProbe(info: ChartsInfo): boolean {
  return info.wasm === 'ok' && info.env.tmux === true && info.probe === 'unknown' && chartsDecision(info).mode === 'image';
}

/** The marker's `charts`: `cctop pane status` prints it. */
export function chartsMarker(info: ChartsInfo): Record<string, string> {
  const { mode, why } = chartsDecision(info);
  const out: Record<string, string> = { mode, why, wasm: info.wasm };
  if (info.fix !== undefined) out.fix = info.fix;
  return out;
}

// ---------------------------------------------------------------------------
// The wasm: `alloc(len) -> ptr`, `free(ptr, len)`, `render(kind, specPtr,
// specLen, cols, rows, scale, mode) -> ptr` to `[u32 LE len][bytes]`, the
// caller freeing `4 + len`. Mode 0 is a PNG, mode 1 the Raster `cells` prop,
// modes 2 and 3 the same two in the light palette, 4 and 5 an SVG's text in
// the dark and the light one (#82).
// `render_cell_px(kind, specPtr, specLen, cols, rows, cellW, cellH, mode)`
// is `render` with the cell's pixels given: the pane's PNGs go through it.

/** Chart kinds in the index order `render` takes: the names `spec.kind` carries. */
export const CHART_KINDS = ['area_forecast', 'cumulative_forecast', 'bars', 'pills', 'heat', 'stacked_bar', 'progress', 'turn_area', 'hill'] as const;

type Exports = {
  memory: { buffer: ArrayBuffer };
  alloc(len: number): number;
  free(ptr: number, len: number): void;
  render(kind: number, ptr: number, len: number, cols: number, rows: number, scale: number, mode: number): number;
  render_cell_px(kind: number, ptr: number, len: number, cols: number, rows: number, cellW: number, cellH: number, mode: number): number;
};

// The runtime's built-ins, each looked up at the call: plugin code runs
// without a JIT, where a loop over every byte is slow (#66). Neither
// `lib: es2023` nor the 2.1.332 d.ts declares them, so they are typed here,
// and each has the old loop behind it.
type Builtins = {
  btoa?: (binary: string) => string;
  atob?: (text: string) => string;
  TextDecoder?: new () => { decode(bytes: Uint8Array): string };
};
const builtins = (): Builtins => globalThis as unknown as Builtins;
const ABC = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
/** Bytes per `String.fromCharCode.apply`: well under any engine's argument limit. */
const CHUNK = 0x8000;

/** Standard base64 of `bytes` (the `Image` source's `png` and a Raster's cells are this). */
export function toBase64(bytes: Uint8Array): string {
  const own = (bytes as Uint8Array & { toBase64?: () => string }).toBase64;
  if (typeof own === 'function') return own.call(bytes);
  const { btoa } = builtins();
  if (typeof btoa === 'function') {
    let binary = '';
    for (let i = 0; i < bytes.length; i += CHUNK) binary += String.fromCharCode.apply(null, bytes.subarray(i, i + CHUNK) as unknown as number[]);
    return btoa(binary);
  }
  let out = '';
  for (let i = 0; i < bytes.length; i += 3) {
    const a = bytes[i] ?? 0;
    const b = bytes[i + 1] ?? 0;
    const c = bytes[i + 2] ?? 0;
    const n = (a << 16) | (b << 8) | c;
    out += ABC.charAt((n >> 18) & 63) + ABC.charAt((n >> 12) & 63);
    out += i + 1 < bytes.length ? ABC.charAt((n >> 6) & 63) : '=';
    out += i + 2 < bytes.length ? ABC.charAt(n & 63) : '=';
  }
  return out;
}

/** Bytes as text, one character a byte: the wasm's Raster cells are ASCII base64. */
function latin1(bytes: Uint8Array): string {
  const { TextDecoder } = builtins();
  if (typeof TextDecoder === 'function') return new TextDecoder().decode(bytes);
  let text = '';
  for (const b of bytes) text += String.fromCharCode(b);
  return text;
}

/** The chart renderer over one instantiated charts.wasm. Both answer null when the module refuses the spec. */
export type ChartRenderer = {
  /** How many times `render` was called into the wasm: one per picture drawn. */
  readonly renders: number;
  /** A PNG as base64, `cols * cell.w` by `rows * cell.h` pixels. */
  png(spec: { kind: string }, cols: number, rows: number, cell: CellPx, palette?: Palette): string | null;
  /** The Raster `cells` prop: base64 of u32 triplets. */
  cells(spec: { kind: string }, cols: number, rows: number, palette?: Palette): string | null;
  /** The text of an SVG, `cols * 16` by `rows * 32` units (#82). */
  svg(spec: { kind: string }, cols: number, rows: number, palette?: Palette): string | null;
};

const encoder = (): { encode(s: string): Uint8Array } =>
  new (globalThis as unknown as { TextEncoder: new () => { encode(s: string): Uint8Array } }).TextEncoder();

/** Instantiates a compiled charts.wasm; throws when it lacks an export the wrapper calls. */
export async function instantiateCharts(module: WebAssembly.Module): Promise<ChartRenderer> {
  const instance = await WebAssembly.instantiate(module, {});
  const ex = instance.exports as unknown as Exports;
  for (const name of ['memory', 'alloc', 'free', 'render', 'render_cell_px'] as const) {
    if (ex[name] === undefined) throw new Error(`charts.wasm has no export \`${name}\``);
  }
  let renders = 0;
  const light = (palette: Palette | undefined): number => (palette === 'light' ? 2 : 0);
  // One wasm call: `draw` gets the spec's pointer and length, the result is
  // `[u32 LE len][bytes]`, both freed here.
  const call = (spec: { kind: string }, draw: (kind: number, ptr: number, len: number) => number): Uint8Array | null => {
    const kind = (CHART_KINDS as readonly string[]).indexOf(spec.kind);
    if (kind < 0) return null;
    renders += 1;
    const json = encoder().encode(JSON.stringify(spec));
    const sp = ex.alloc(json.length);
    new Uint8Array(ex.memory.buffer, sp, json.length).set(json);
    let out = 0;
    try {
      out = draw(kind, sp, json.length);
    } finally {
      ex.free(sp, json.length);
    }
    const len = new DataView(ex.memory.buffer).getUint32(out, true);
    const bytes = new Uint8Array(ex.memory.buffer, out + 4, len).slice();
    ex.free(out, 4 + len);
    return bytes.length === 0 ? null : bytes;
  };
  return {
    get renders() {
      return renders;
    },
    png: (spec, cols, rows, cell, palette) => {
      const bytes = call(spec, (kind, sp, len) => ex.render_cell_px(kind, sp, len, cols, rows, cell.w, cell.h, light(palette)));
      return bytes === null ? null : toBase64(bytes);
    },
    cells: (spec, cols, rows, palette) => {
      const bytes = call(spec, (kind, sp, len) => ex.render(kind, sp, len, cols, rows, 1, 1 + light(palette)));
      return bytes === null ? null : latin1(bytes);
    },
    svg: (spec, cols, rows, palette) => {
      const bytes = call(spec, (kind, sp, len) => ex.render(kind, sp, len, cols, rows, PNG_SCALE, palette === 'light' ? 5 : 4));
      return bytes === null ? null : latin1(bytes);
    },
  };
}

/** What `startCharts` leaves the pane with: a renderer, or none and the reason. */
export type ChartsRuntime = { wasm: 'ok'; renderer: ChartRenderer } | { wasm: 'failed'; renderer: null; error: string };

/**
 * Compiles and instantiates once. A failure is logged once and answered as
 * `failed`, never thrown: the pane then draws the cells the query carries.
 */
export async function startCharts(compile: () => Promise<WebAssembly.Module>, log: (text: string) => void): Promise<ChartsRuntime> {
  try {
    return { wasm: 'ok', renderer: await instantiateCharts(await compile()) };
  } catch (err) {
    const error = err instanceof Error ? err.message : String(err);
    log(`cctop: charts.wasm unavailable, drawing the query's cells: ${error}`);
    return { wasm: 'failed', renderer: null, error };
  }
}

/** A chart's cells as a Raster takes them. */
export type RasterCells = { cols: number; rows: number; cells: string };

/**
 * The cells for a chart's Raster: the wasm's at the size asked for, else (no
 * renderer, or the wasm refused the spec) the query's `fallback_cells`, which
 * are drawn at the chart's default size.
 */
export function chartCells(
  renderer: ChartRenderer | null,
  chart: { spec: { kind: string }; fallback_cells: RasterCells },
  cols: number,
  rows: number,
  palette: Palette = 'dark',
): RasterCells {
  const cells = renderer?.cells(chart.spec, cols, rows, palette) ?? null;
  return cells === null ? chart.fallback_cells : { cols, rows, cells };
}

/** A chart as a terminal draws it: a PNG for an `Image`, or the cells of a `Raster`, and the box of cells it fills. */
export type Picture = { kind: 'image'; png: string; cols: number; rows: number } | { kind: 'raster'; cells: string; cols: number; rows: number };

/** A chart as an app draws it: the text of an `Svg` (#82), and the box of cells it fills. */
export type SvgPicture = { kind: 'svg'; svg: string; cols: number; rows: number };

/** The cells `x0..x1` of a chart that stand for turn `x`. */
export type Span = { x: number; x0: number; x1: number };

/** One picture the overview draws: its key, its spec, the box it fills, and the query's cells for it. */
export type PictureJob = {
  /** The `Image` / `Raster` key, and the picture cache's. */
  key: string;
  spec: { kind: string };
  cols: number;
  rows: number;
  /** The widest this box gets at this pane width, when text beside it changes its width; what `imagePlan` goes by instead of `cols`. */
  widest?: number;
  /** Cells only, whatever the mode (the sparkline form). */
  cells: boolean;
  /** The query's cells at the spec's default size: what is drawn when the wasm is not there. */
  fallback?: RasterCells;
  /** The chart as `cctop` drew it (`query --columns`, the engine's pictures, #77): taken without a wasm call when it is for this box. */
  native?: Drawn;
  /** The chart's turns, where it has some: they meet and cover `0..cols`. Its cells are drawn one Raster a turn (#80). */
  spans?: readonly Span[];
};

/**
 * A chart `cctop` drew at the pane's box (#77): `cells` for a Raster, or a
 * `png` at `cell` pixels a cell for an Image; `frames` are the in-between
 * cells of a change where charts may move (#80, motion.ts), sent once.
 */
export type Drawn = { key: string; cols: number; rows: number; palette: Palette; cells?: string; png?: string; cell?: CellPx; frames?: string[] };

/** PNGs are drawn at twice an assumed 8 × 16 px cell (spec §3). */
export const PNG_SCALE = 2;

/** The pixels a PNG gives one cell. */
export type CellPx = { w: number; h: number };

/** Where the terminal says nothing of its cells: 16 × 32 px, twice an 8 × 16 cell. */
export const DEFAULT_CELL: CellPx = { w: 8 * PNG_SCALE, h: 16 * PNG_SCALE };

/**
 * The pixels a PNG gives one cell, from what the terminal says of its cells
 * (`cellPixels`): the proportion, not the density. A row stays 32 px, so the
 * sharpness is today's; the width follows the cell's shape, between 12 and
 * 16 px, so no picture is larger than at 16 × 32 and the budget holds. A
 * terminal that reports points and one that reports device pixels give the
 * same. Nothing said, or nothing usable: 16 × 32.
 */
export function cellPx(pixels: { width: number; height: number } | undefined): CellPx {
  if (pixels === undefined) return DEFAULT_CELL;
  const { width, height } = pixels;
  if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) return DEFAULT_CELL;
  const h = DEFAULT_CELL.h;
  return { w: Math.min(16, Math.max(12, Math.round((h * width) / height))), h };
}

/** The widest and tallest an `Image` may be (the d.ts: columns and rows 1 to 255); a wider box is drawn as cells. */
export const IMAGE_MAX_CELLS = 255;

/** The most `Image` source Claude Code takes in one tree, in decoded bytes; a tree over it is refused whole. */
export const IMAGE_SOURCE_LIMIT = 2 * 1024 * 1024;

/** Kept free below the limit. */
export const IMAGE_RESERVE = 64 * 1024;

/** Everything a PNG carries beside its pixels: signature, IHDR, IDAT and IEND framing (57), the zlib header and checksum (6), and a full palette with its alphas (12 + 768, 12 + 256). */
const PNG_FRAMING = 57 + 6 + 780 + 268;

/** The most bytes a PNG of `cols` × `rows` cells can take at `cell`, whatever is drawn in it. */
export function pngBound(cols: number, rows: number, cell: CellPx = DEFAULT_CELL): number {
  // encode_png_limited (crates/cctop-charts) keeps a picture to 256 colours
  // and writes one byte a pixel and one before each line, and stores the data
  // in blocks of 65535 (5 bytes each) when compressing does not make it
  // smaller: no picture is larger than that.
  const raw = rows * cell.h * (cols * cell.w + 1);
  return raw + Math.ceil(raw / 65535) * 5 + PNG_FRAMING;
}

/** A job's box at its widest. */
const widestOf = (job: PictureJob): number => Math.max(job.cols, job.widest ?? 0);

/** Whether a job's box is one an `Image` can take, at its widest. */
const fitsImage = (job: PictureJob): boolean => !job.cells && widestOf(job) <= IMAGE_MAX_CELLS && job.rows <= IMAGE_MAX_CELLS;

/**
 * The keys of the jobs drawn as pictures; the rest are cells. Takes the jobs
 * in their order, skipping one that does not fit what is left of the budget.
 * Each is charged the most its box can take, not what its PNG takes now:
 * that moves with every poll, so a chart near the edge would flip between
 * picture and cells. This way the choice changes only when a box does.
 */
export function imagePlan(jobs: readonly PictureJob[], mode: ChartsMode, cell: CellPx = DEFAULT_CELL): ReadonlySet<string> {
  const plan = new Set<string>();
  if (mode !== 'image') return plan;
  let left = IMAGE_SOURCE_LIMIT - IMAGE_RESERVE;
  for (const job of jobs) {
    if (!fitsImage(job)) continue;
    const bytes = pngBound(widestOf(job), job.rows, cell);
    if (bytes > left) continue;
    left -= bytes;
    plan.add(job.key);
  }
  return plan;
}

/**
 * The job's own drawing from `cctop` when it is for this box, mode, cell
 * and palette: an Image from its `png` (image mode, a box an Image takes, drawn at
 * `cell`), else a Raster from its `cells`; null when it is for another one,
 * so the wasm draws it.
 */
export function nativePicture(job: PictureJob, mode: ChartsMode, cell: CellPx = DEFAULT_CELL, palette: Palette = 'dark'): Picture | null {
  const n = job.native;
  if (n === undefined || n.cols !== job.cols || n.rows !== job.rows || n.palette !== palette) return null;
  if (mode === 'image' && fitsImage(job)) {
    if (n.png === undefined || n.cell === undefined || n.cell.w !== cell.w || n.cell.h !== cell.h) return null;
    return { kind: 'image', png: n.png, cols: n.cols, rows: n.rows };
  }
  return n.cells === undefined ? null : { kind: 'raster', cells: n.cells, cols: n.cols, rows: n.rows };
}

/**
 * The picture for one job: `cctop`'s own drawing when it is for this box
 * (`nativePicture`, no wasm call), else a PNG at `cell` in image mode (one wasm call) when the box
 * is one an `Image` can take, else cells at the job's size (one wasm call),
 * else the query's cells when they are no taller than the box (the sparkline
 * form keeps its one row), cut to the box's width; null when there is none of these.
 */
export function drawPicture(renderer: ChartRenderer | null, job: PictureJob, mode: ChartsMode, cell: CellPx = DEFAULT_CELL, palette: Palette = 'dark'): Picture | null {
  const native = nativePicture(job, mode, cell, palette);
  if (native !== null) return native;
  if (mode === 'image' && renderer !== null && fitsImage(job)) {
    const png = renderer.png(job.spec, job.cols, job.rows, cell, palette);
    if (png !== null) return { kind: 'image', png, cols: job.cols, rows: job.rows };
  }
  const cells = renderer?.cells(job.spec, job.cols, job.rows, palette) ?? null;
  if (cells !== null) return { kind: 'raster', cells, cols: job.cols, rows: job.rows };
  if (job.fallback === undefined || job.fallback.rows > job.rows) return null;
  const fit = clipCells(job.fallback, job.cols);
  return fit === null ? null : { kind: 'raster', cells: fit.cells, cols: fit.cols, rows: fit.rows };
}

/** What an app's charts were drawn from, and the drawings: one of these for each surface. */
export type SvgCache = Map<string, { key: string; svg: string | null }>;

/**
 * The charts of an app (#82): each job's SVG, drawn again only when its spec,
 * box or palette moved since `cache` had it. A chart the wasm refuses, and
 * every one without the wasm, is absent: its words stand in for it.
 */
export function svgPictures(renderer: ChartRenderer | null, jobs: readonly PictureJob[], palette: Palette, cache: SvgCache): { get(key: string): SvgPicture | undefined } {
  const now = new Set(jobs.map((j) => j.key));
  for (const key of [...cache.keys()]) if (!now.has(key)) cache.delete(key);
  if (renderer !== null) {
    for (const job of jobs) {
      const key = `${JSON.stringify(job.spec)}|${job.cols}x${job.rows}|${palette}`;
      if (cache.get(job.key)?.key !== key) cache.set(job.key, { key, svg: renderer.svg(job.spec, job.cols, job.rows, palette) });
    }
  }
  const boxes = new Map(jobs.map((j) => [j.key, j]));
  return {
    get: (key) => {
      const svg = cache.get(key)?.svg;
      const box = boxes.get(key);
      return svg === undefined || svg === null || box === undefined ? undefined : { kind: 'svg', svg, cols: box.cols, rows: box.rows };
    },
  };
}

/** Bytes per Raster cell: three little-endian u32s (char, fg, bg). */
const CELL_BYTES = 12;

/** The bytes of standard base64 (the inverse of `toBase64`); null when it is not base64. */
export function fromBase64(text: string): Uint8Array | null {
  const own = (Uint8Array as unknown as { fromBase64?: (text: string) => Uint8Array }).fromBase64;
  if (typeof own === 'function') {
    try {
      return own(text);
    } catch {
      return null;
    }
  }
  const { atob } = builtins();
  if (typeof atob === 'function') {
    let binary: string;
    try {
      binary = atob(text);
    } catch {
      return null;
    }
    return Uint8Array.from(binary, (c) => c.charCodeAt(0));
  }
  const body = text.replace(/=+$/, '');
  if (body.length % 4 === 1) return null;
  const out = new Uint8Array(Math.floor((body.length * 3) / 4));
  let n = 0;
  let bits = 0;
  let o = 0;
  for (let i = 0; i < body.length; i++) {
    const v = ABC.indexOf(body.charAt(i));
    if (v < 0) return null;
    n = (n << 6) | v;
    bits += 6;
    if (bits >= 8) {
      bits -= 8;
      out[o++] = (n >> bits) & 255;
    }
  }
  return out;
}

/**
 * The query's cells cut to a box `cols` wide: each row keeps its first
 * `cols` cells (the left of the chart, where the axis is). Cells no wider
 * than the box come back as they are; null when the cells don't decode to
 * `cols × rows` cells.
 */
export function clipCells(cells: RasterCells, cols: number): RasterCells | null {
  if (cells.cols <= cols) return cells;
  if (cols < 1) return null;
  const bytes = fromBase64(cells.cells);
  if (bytes === null || bytes.length !== cells.cols * cells.rows * CELL_BYTES) return null;
  const out = new Uint8Array(cols * cells.rows * CELL_BYTES);
  for (let r = 0; r < cells.rows; r++) {
    const from = r * cells.cols * CELL_BYTES;
    out.set(bytes.subarray(from, from + cols * CELL_BYTES), r * cols * CELL_BYTES);
  }
  return { cols, rows: cells.rows, cells: toBase64(out) };
}

/** The base64 of one cell: three u32s are 12 bytes, 16 characters, no padding. */
const CELL_CHARS = 16;

/** The cells of one turn, cut out of a chart's text row by row: no decoding, which would loop over every byte. */
export function sliceCells(cells: string, cols: number, rows: number, span: Span): string {
  let out = '';
  for (let r = 0; r < rows; r++) out += cells.slice((r * cols + span.x0) * CELL_CHARS, (r * cols + span.x1) * CELL_CHARS);
  return out;
}

/** The key of a turn's Raster, and of the Box it is in. */
export const sliceKey = (key: string, x: number): string => `${key}:${x}`;

/** Whether a raster can be cut at `spans`: they end where it does, and it has all its cells. */
export const canSlice = (p: { cells: string; cols: number; rows: number }, spans: readonly Span[]): boolean =>
  spans.at(-1)?.x1 === p.cols && p.cells.length === p.cols * p.rows * CELL_CHARS;

/**
 * What a picture is drawn from, as text: the spec, the box, the mode, the
 * palette and, for a PNG, the cell's pixels. Two jobs with the same key draw the same
 * picture, so only a changed key is drawn again. The text itself is the key:
 * the comparison is native, where a hash would loop over every character.
 */
export function pictureKey(job: PictureJob, mode: ChartsMode, cell: CellPx = DEFAULT_CELL, palette: Palette = 'dark'): string {
  const how = job.cells ? 'cells' : mode;
  return `${JSON.stringify(job.spec)}|${job.cols}x${job.rows}|${how}|${palette}` + (how === 'image' ? `|${cell.w}x${cell.h}` : '');
}
