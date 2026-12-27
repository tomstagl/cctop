// The pane on the Overview with a scripted engine that draws its charts
// (#77): what the tests of its rounds and of their motion (#80) share.
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fakeEngine, fakeOn, paneRender, type FakeChild, type ProcessScript } from './harness';
import { QUERY_FIXTURES, fixture } from './fixture';
import { whole } from './slices';
import { register } from '../../plugin/hooks/pane';
import { instantiateCharts, type ChartRenderer, type Drawn } from '../../plugin/hooks/charts';

export const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
export const SESSION = 'fake-session';
export const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;
export const MANIFEST = '/plugins/cctop/.claude-plugin/plugin.json';
export const manifest = readFileSync(join(__dirname, '..', '..', '..', 'plugin', '.claude-plugin', 'plugin.json'), 'utf8');
export const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });
export const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
/** The same without a timer's wait, for tests of many steps that wait for nothing real (a wasm being compiled is). */
export const settleFast = () => new Promise<void>((resolve) => void setImmediate(resolve));

export const CHART_VERBS = ['summary', 'dashboard', 'overview', 'coach', 'tools', 'files', 'agents', 'advice', 'events'];
export const CHART_HELP = `Commands:\n${CHART_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n      --columns <COLUMNS>  The asker's width\n      --palette <PALETTE>  The background\n`;
export const BODY = 105;
export type RawChart = { id: string; spec: { kind: string; series: { points: { y: number }[] }[] }; bar?: { kind: string }; drawn?: Drawn; bar_drawn?: Drawn };
export type RawOverview = { charts: RawChart[]; page: { charts: RawChart[] } };

/** Fixture B's overview as a binary with `--columns 105` answers it, and the same without its drawings (what the engine's answer carries). */
export function cols105(): { full: RawOverview; bare: RawOverview; drawn: Map<string, Drawn> } {
  const full = fixture<RawOverview>('overview-cols105-b');
  const drawn = new Map<string, Drawn>();
  const bare = JSON.parse(JSON.stringify(full)) as RawOverview;
  for (const c of [...bare.charts, ...bare.page.charts]) {
    if (c.drawn) drawn.set(c.drawn.key, c.drawn);
    if (c.bar_drawn) drawn.set(c.bar_drawn.key, c.bar_drawn);
    delete c.drawn;
    delete c.bar_drawn;
  }
  return { full, bare, drawn };
}

let localP: Promise<ChartRenderer> | null = null;
/** A renderer of the test's own: the engine's stand-in, apart from the pane's. */
export function local(): Promise<ChartRenderer> {
  localP ??= (async () => {
    const bytes = readFileSync(join(__dirname, '..', '..', '..', 'plugin', 'hooks', 'charts.wasm'));
    const wa = (globalThis as unknown as { WebAssembly: { compile(b: Uint8Array): Promise<WebAssembly.Module> } }).WebAssembly;
    return instantiateCharts(await wa.compile(bytes));
  })();
  return localP;
}

/** `pane` is what `cctop query config` answers for `[pane]`; `isFast` steps with `settleFast`. */
export function chartsBoot(env: Record<string, string>, opts: { children?: ((argv: string[]) => 'accept' | Error) | null; pane?: Record<string, unknown>; isFast?: boolean } = {}) {
  const wait = opts.isFast === true ? settleFast : settle;
  const { full } = cols105();
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(CHART_HELP),
    'cctop query config': ok(JSON.stringify({ schema: 1, pane: opts.pane ?? { charts: 'auto' } })),
    [`cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns ${BODY} --palette dark`]: ok(JSON.stringify(full)),
  };
  for (const verb of CHART_VERBS.filter((v) => v !== 'overview')) {
    process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb === 'dashboard' ? 'dashboard-b' : (verb as (typeof QUERY_FIXTURES)[number]))));
  }
  const $ = fakeEngine({
    now: T0,
    env: { HOME: '/home/user', ...env },
    process,
    files: { [MANIFEST]: manifest },
    children: opts.children === undefined ? () => 'accept' : (opts.children ?? undefined),
  });
  const surface = { columns: 200, bodyColumns: BODY };
  const { on, dispatch } = fakeOn($, { surface });
  register(on, {});
  const advance = async (ms: number) => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await wait();
  };
  const render = () => dispatch<RenderElement>('ui.render', paneRender('cctop', surface.columns, { bodyColumns: surface.bodyColumns }));
  const open = async () => {
    await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: true }, () => ({ cwd: '/p' }));
    for (let i = 0; i < 4; i++) await wait();
    await dispatch('command.run', { command: 'cctop-pane', args: 'overview', origin: 'person' });
    for (let i = 0; i < 4; i++) await wait();
    await render();
    await advance(1);
  };
  const child = () => $.children?.opened.at(-1) as FakeChild;
  const wants = () => child().sent.filter((t) => t.startsWith('{"want"')).map((t) => (JSON.parse(t) as { want: Record<string, unknown> }).want);
  const hello = (draws: string[] | undefined, palettes: string[] | null = draws ? ['dark', 'light'] : null) =>
    child().out(`${JSON.stringify({ kind: 'hello', schema: 1, version: '0.12.0', verbs: CHART_VERBS, ...(draws ? { draws } : {}), ...(palettes ? { palettes } : {}) })}\n`);
  let seq = 0;
  const round = (answers: Record<string, unknown>, extra: Record<string, unknown> = {}) => {
    seq += 1;
    child().out(`${JSON.stringify({ kind: 'round', seq, ms: 20, answers, errors: {}, answered: Object.keys(answers), ...extra })}\n`);
  };
  /** Every other verb's answer from the fixtures, and the overview as `overview`. */
  const answers = (overview: unknown) => {
    const out: Record<string, unknown> = { overview };
    for (const verb of CHART_VERBS.filter((v) => v !== 'overview')) out[verb] = fixture(verb === 'dashboard' ? 'dashboard-b' : (verb as (typeof QUERY_FIXTURES)[number]));
    return out;
  };
  return { $, surface, dispatch, advance, render, open, child, wants, hello, round, answers };
}

export const chartNodes = (tree: unknown, type: string): { props?: Record<string, unknown> }[] => {
  const out: { props?: Record<string, unknown> }[] = [];
  const walk = (n: unknown) => {
    if (n === null || typeof n !== 'object') return;
    if (Array.isArray(n)) return n.forEach(walk);
    const node = n as { type?: unknown; props?: Record<string, unknown>; children?: unknown };
    if (node.type === type && typeof node.props?.key === 'string' && /^(page|chart)-(context|cost|cache|tools|spend|cost_per_turn|tool_calls)(-bar)?$/.test(node.props.key as string)) out.push(node);
    walk(node.children);
    walk(node.props?.children);
  };
  walk(whole(tree as RenderElement));
  return out;
};
