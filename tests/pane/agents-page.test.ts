import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { RenderElement, RenderNode } from 'claude-code';
import { fakeElements, fakeEngine, fakeOn, paneRender, type ProcessScript } from './harness';
import { register } from '../../plugin/hooks/pane';
import { OPTIONAL_VERBS, QUERY_VERBS, initialModel, reduce, unsupportedVerbs, type Action, type Model } from '../../plugin/hooks/model';
import { wantedVerbs } from '../../plugin/hooks/poller';
import { FILLED } from '../../plugin/hooks/views/coach-page';
import { PALETTES } from '../../plugin/hooks/views/overview-charts';
import { captionRows } from '../../plugin/hooks/views/timeline';
import { renderAgents, type AgentsActions } from '../../plugin/hooks/views/agents';
import { agentsLayout, agentsPageOf, renderAgentsPage, type AgentsPage, type AgentsPageInput } from '../../plugin/hooks/views/agents-page';
import { renderToText } from './render';
import { fixture } from './fixture';

// The Agents page (#90): the pages the TUI drew (agents-rows.json, written by
// src/ui/agents_page.rs beside its snapshots) drawn by the pane, the button and
// the presses it alone has, and the list of them all behind them.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses);
const WIDTHS = [46, 50, 62, 80, 105, 190];
const NAMES = ['drawing', 'none', 'one', 'twenty', 'failed', 'team', 'workflow', 'background', 'servers', 'long', 'start', 'names', 'hours', 'crowd', 'costly'];
const RUN = 'wf_0aa065ff-0a0';

const TUI = (): Record<string, unknown> => fixture('agents-rows');
const page = (name: string): AgentsPage => agentsPageOf(TUI()[name])!;
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__agents_page__tests__agents_page_${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

const quiet = { fill: () => undefined, list: () => undefined, open: () => undefined };
function draw(p: AgentsPage, columns: number, more: Partial<AgentsPageInput> = {}): { tree: RenderElement; lines: string[] } {
  presses.clear();
  const tree = renderAgentsPage(p, columns, { el, palette: 'dark', actions: quiet, ...more });
  return { tree, lines: renderToText(tree, columns) };
}

type Node = { type: string; props?: Record<string, unknown>; children?: RenderNode[] };
function all(tree: RenderElement, type?: string): Node[] {
  const out: Node[] = [];
  const walk = (node: RenderNode | undefined): void => {
    if (node === undefined || node === null || typeof node === 'string' || node.type === 'engine') return;
    const n = node as Node;
    if (type === undefined || n.type === type) out.push(n);
    for (const c of n.children ?? []) walk(c);
  };
  walk(tree);
  return out;
}

/** A pane's rows as the TUI has them: without the button, or the row that has nothing else, and without the `›`. */
function asTui(rows: string[]): string[] {
  return rows.flatMap((r) => {
    const bare = r.replace(/\[?Put \/mcp in the box\]?/, '').trimEnd();
    return bare !== r && bare.trim() === '' ? [] : [bare.replace(/ *›$/, '')];
  });
}

test("the page is the TUI's, row for row, at every width of its snapshots", () => {
  assert.deepEqual(Object.keys(TUI()), NAMES);
  for (const name of NAMES) {
    for (const columns of WIDTHS) {
      const p = page(name);
      const want = snapshot(`${name}_${columns}`);
      // Where nothing can be pressed there is no button and no `›`.
      const plain = draw(p, columns, { actions: undefined });
      assert.deepEqual(plain.lines, want, `${name} at ${columns}, plain`);
      assert.equal(all(plain.tree, 'Button').length, 0);
      const { lines } = draw(p, columns);
      const l = agentsLayout(p, columns);
      const from = l.form === 'beside' ? 1 + l.t + 3 : 0;
      const part = (rows: string[]): string[] => {
        const cut = rows.map((r) => r.slice(from).trimEnd());
        while (cut.at(-1) === '') cut.pop();
        return cut;
      };
      assert.deepEqual(asTui(part(lines)), part(want), `${name} at ${columns}`);
      if (from > 0) assert.deepEqual(lines.map((r) => r.slice(0, from).trimEnd()).slice(0, want.length), want.map((r) => r.slice(0, from).trimEnd()), `${name} at ${columns}, left`);
    }
  }
});

test('the drawing at 62 columns, with its button beside the server', () => {
  const { lines, tree } = draw(page('drawing'), 62);
  assert.equal(lines.length, 30, lines.join('\n'));
  assert.ok(lines.some((l) => /◆ playwright needs a login {3}\W*Put \/mcp in the box/.test(l)), lines.join('\n'));
  assert.match(lines.at(-1)!, /^ All 3 helpers, 3 teammates, 1 workflow run and 3 servers +›$/);
  assert.match(lines.find((l) => l.includes('Workflow'))!, /≈\$1\.20 ›$/);
  assert.deepEqual(all(tree, 'Button').map((b) => b.props?.key), ['agents-run-wf_build', 'agents-page-do', 'agents-list']);
});

const base = (more: Action[] = []): Model => [{ type: 'binary', binary: 'present' } as Action, ...more].reduce(reduce, { ...initialModel(), view: 'agents' as const, open: true });
const modelOf = (answer: unknown, agents: unknown, more: Action[] = []): Model => base([{ type: 'verbs', verbs: [...QUERY_VERBS], isRoundSupported: true }, { type: 'query', verb: 'agents-page', data: answer }, { type: 'query', verb: 'agents', data: agents }, ...more]);

/** The Agents view of a model, with what its presses did. */
function view(model: Model, columns: number): { lines: string[]; tree: RenderElement; did: string[] } {
  const did: string[] = [];
  const say = (what: string) => (x: string | null) => void did.push(`${what} ${x}`);
  presses.clear();
  const tree = renderAgents(model, el, columns, 0, { el: el as unknown as AgentsActions['el'], open: say('open'), jump: say('jump'), fill: say('fill'), show: say('show') });
  return { lines: renderToText(tree, columns), tree, did };
}

test('the button fills the box and never sends; it names no key', () => {
  for (const columns of [30, ...WIDTHS]) {
    const model = modelOf(TUI().drawing, {});
    const { tree, did, lines } = view(model, columns);
    for (const b of all(tree, 'Button')) assert.equal(b.props?.hotkey, undefined);
    presses.get('agents-page-do')!();
    assert.deepEqual(did, ['fill /mcp']);
    // Then the row under it says so, and nothing moves.
    const after = view(reduce(model, { type: 'coach.filled', text: '/mcp' }), columns).lines;
    assert.equal(after.length, lines.length);
    const row = after.findIndex((l) => l.includes('✓ In your prompt box'));
    assert.match(after[row - 1]!, /\/mcp/, `${columns}`);
    const other = view(reduce(model, { type: 'coach.filled', text: 'something else' }), columns);
    assert.deepEqual(other.lines, lines);
  }
});

test('the list is one press away', () => {
  const agents = fixture('agents');
  const model = modelOf(fixture('agents-page'), agents);
  for (const columns of WIDTHS) {
    const first = view(model, columns);
    const last = all(first.tree, 'Button').at(-1)!;
    assert.equal(last.props?.key, 'agents-list');
    presses.get('agents-list')!();
    assert.deepEqual(first.did, ['show list']);
    const behind = view(reduce(model, { type: 'agents.body', body: 'list' }), columns);
    assert.match(behind.lines[0]!, /^─── every helper ─+ .*0: agents.* ───$/);
    presses.get('agents-page-back')!();
    assert.deepEqual(behind.did, ['show page']);
    // What the view showed before the page, under the way back.
    const old = view(base([{ type: 'query', verb: 'agents', data: agents }]), columns);
    assert.deepEqual(behind.lines.slice(1), old.lines);
  }
  // Waste, what came back, the restarts of a server.
  const servers = { ...(agents as object), mcp: [{ name: 'github', pid: 1, restarts: 2, rss: { value: 41 << 20, unit: 'bytes', metric_id: 'mcp_rss', approx: false }, calls: { value: 3, unit: 'count', metric_id: 'mcp_calls', approx: false } }] };
  const all80 = view(modelOf(TUI().drawing, servers, [{ type: 'agents.body', body: 'list' }]), 80).lines.join('\n');
  assert.ok(all80.includes('↻2') && all80.includes('0.00'), all80);
});

test('the list has a row for every server the page counts', () => {
  const agents = { ...(fixture('agents') as object), mcp_needs_auth: ['github', 'jira'], mcp_failed: ['linear', 'jira'], mcp_stopped: ['playwright'] };
  const model = modelOf(TUI().drawing, agents, [{ type: 'agents.body', body: 'list' }]);
  for (const columns of [30, ...WIDTHS]) {
    const lines = view(model, columns).lines.map((l) => l.replace(/[│ ]+/g, ' ').trim());
    assert.deepEqual(
      lines.filter((l) => /^mcp /.test(l)),
      ['mcp github needs a login', 'mcp jira needs a login', 'mcp linear failed to start', 'mcp playwright stopped'],
      `${columns}`,
    );
  }
});

test('a run opens its detail from the page and from the list, and back returns to each', () => {
  const model = modelOf(fixture('agents-page-wlive'), fixture('agents-w'));
  for (const body of ['page', 'list'] as const) {
    const from = reduce(model, { type: 'agents.body', body });
    const before = view(from, 80);
    presses.get(body === 'page' ? `agents-run-${RUN}` : RUN)!();
    assert.deepEqual(before.did, [`open ${RUN}`]);
    const open = reduce(from, { type: 'agents.run', run: RUN });
    const detail = view(open, 80);
    assert.ok(detail.lines.some((l) => l.includes('Verify')) && detail.lines[1]!.includes('back'), detail.lines.join('\n'));
    presses.get('agents-back')!();
    assert.deepEqual(detail.did, ['open null']);
    assert.deepEqual(view(reduce(open, { type: 'agents.run', run: null }), 80).lines, before.lines, body);
  }
});

test('under 60, stacked, beside from 100: never wider than the pane', () => {
  for (const name of NAMES) {
    for (let columns = 20; columns <= 200; columns++) {
      const { lines } = draw(page(name), columns);
      for (const row of lines) assert.ok([...row].length <= columns, `${name} at ${columns}: ${row}`);
    }
  }
  const form = (name: string, columns: number): string => agentsLayout(page(name), columns).form;
  assert.deepEqual([59, 60, 99, 100].map((c) => form('drawing', c)), ['narrow', 'stacked', 'stacked', 'beside']);
  assert.equal(form('twenty', 100), 'stacked');
});

test('a short pane gives up blank rows and no words', () => {
  const whole = draw(page('drawing'), 62).lines;
  const words = whole.filter((l) => l !== '');
  for (const height of [whole.length, 27, 10]) {
    const { lines } = draw(page('drawing'), 62, { height });
    assert.deepEqual(lines.filter((l) => l !== ''), words);
    assert.equal(lines.length, Math.max(height, words.length));
  }
});

test('a command as wide as the column has its time below, as in the TUI', () => {
  const p = page('hours');
  p.background[1]!.name = 'a command of 21 cells';
  const { lines } = draw(p, 100);
  const at = lines.findIndex((l) => l.endsWith('a command of 21 cells'));
  assert.ok(at > 0 && lines[at + 1]!.trimEnd().endsWith('11h 36m'), lines.join('\n'));
});

test('the empty state: the chart in grey, one sentence, nothing to press', () => {
  const { tree, lines } = draw(page('none'), 62);
  assert.ok(lines.includes(' no helpers in these turns'), lines.join('\n'));
  assert.equal(all(tree, 'Button').length, 0);
  const colours = new Set(all(tree, 'Text').map((t) => t.props?.color).filter((c) => c !== undefined));
  assert.deepEqual([...colours], [PALETTES.dark.plain]);
  assert.deepEqual(draw(page('start'), 62).lines.slice(0, 2), ['', ' No turns yet.']);
});

test("without colours the three parts differ; the colours are the palette's, and red is what failed", () => {
  const text = draw(page('drawing'), 62, { isMono: true }).lines.join('\n');
  for (const part of ['▒▒▒', '▚▚▚', '██ a helper ▚▚ a helper that failed', '✗ Run the test suite failed ───', '◐ Review the diff', '● parser']) assert.ok(text.includes(part), `${part}\n${text}`);
  for (const palette of ['dark', 'light'] as const) {
    const c = PALETTES[palette];
    const Button = (props: { children?: RenderNode[] }): RenderElement => ({ type: 'Box', props: {}, children: [props.children].flat() }) as unknown as RenderElement;
    const drawn = (name: string) => all(draw(page(name), 62, { palette, el: { ...el, Button } as unknown as AgentsPageInput['el'] }).tree, 'Text');
    const colours = (prop: string): unknown[] => [...new Set(drawn('drawing').map((t) => t.props?.[prop]).filter((x) => x !== undefined))].sort();
    assert.deepEqual(colours('color'), [...new Set([c.plain, c.strong, c.crit, c.ok, c.accent, c.warn, c.fg])].sort());
    assert.deepEqual(colours('backgroundColor'), [c.plain, c.track].sort());
    const red = (name: string): string[] => [...new Set(drawn(name).filter((t) => t.props?.color === c.crit).map((t) => String(t.children?.[0]).trim()))];
    assert.deepEqual(red('drawing').filter((x) => !/^[▁▂▃▄▅▆▇█]+$/.test(x)), ['✗']);
    assert.deepEqual(red('workflow'), ['56 failed']);
    for (const name of ['none', 'one', 'background']) assert.deepEqual(red(name), [], name);
  }
});

test('a caption keeps its keys at every width', () => {
  const keys = [{ paint: 'strong' as const, words: ['a helper', 'helper'] as [string, string] }, { paint: 'failed' as const, words: ['a helper that failed', 'failed'] as [string, string] }];
  for (let w = 20; w <= 80; w++) {
    const rows = captionRows(['What each turn cost.', 'Cost of each turn.'], keys, w, { palette: 'dark', isMono: false }).map((r) => r.map((x) => x.text).join(''));
    for (const r of rows) assert.ok([...r].length <= w, `${w}: ${r}`);
    assert.equal(rows.join('\n').split('██').length, 3, `${w}`);
  }
});

test('an older cctop keeps its list, and nothing is said of the page', () => {
  const agents = fixture('agents-d');
  const verbs = QUERY_VERBS.filter((v) => !OPTIONAL_VERBS.includes(v));
  const old = base([{ type: 'verbs', verbs, isRoundSupported: true }, { type: 'query', verb: 'agents', data: agents }]);
  const { lines } = view(old, 80);
  assert.ok(lines[0]!.startsWith('╭6 Agents & MCP'), lines[0]);
  assert.ok(!presses.has('agents-page-back'), 'no way back to a page that is not there');
  assert.deepEqual(unsupportedVerbs(old), []);
  assert.ok(!wantedVerbs(old).includes('agents-page') && wantedVerbs(old).includes('agents'));
  assert.ok(wantedVerbs(modelOf({}, {})).includes('agents-page'));
  // Swapped for an older one while the pane is open: what the newer one said goes.
  const swapped = reduce(modelOf(TUI().drawing, agents), { type: 'verbs', verbs, isRoundSupported: true });
  assert.deepEqual(view(swapped, 80).lines, lines);
  // An answer without a page is none.
  for (const odd of [undefined, null, [], {}, { turns: [1] }, 'x']) assert.equal(agentsPageOf(odd), null);
});

test("the page's row keys are metric ids", () => {
  const ids = new Set([...readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8').matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const keys = new Set(all(draw(page('drawing'), 62).tree).map((n) => n.props?.key).filter((k): k is string => typeof k === 'string' && !k.startsWith('agents-')));
  assert.deepEqual([...keys].sort(), ['agent_state', 'agent_workflows', 'cost_per_turn', 'mcp_calls', 'team_cost', 'teammate_state', 'workflow_failed']);
  for (const k of keys) assert.ok(ids.has(k), k);
});

// -- the pane: what a press does ---------------------------------------------

const SESSION = 'fake-session';
const ok = (stdout: string) => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

test('in the pane: a press fills an empty box, opens the list and a run, and comes back', async () => {
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  const drawing = { ...(TUI().drawing as object), runs: (TUI().workflow as { runs: unknown }).runs };
  for (const verb of QUERY_VERBS) {
    const answer = verb === 'agents-page' ? drawing : verb === 'agents' ? fixture('agents-w') : fixture(verb);
    process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(answer));
  }
  const $ = fakeEngine({ env: { HOME: '/home/user', NO_COLOR: '1' }, process });
  const { on, dispatch } = fakeOn($, { surface: { columns: 160, bodyColumns: 62 } });
  register(on, {});
  const step = async (ms: number): Promise<void> => {
    $.clock.tick(ms);
    for (let i = 0; i < 8; i++) await new Promise<void>((resolve) => setTimeout(resolve, 0));
  };
  const text = async (): Promise<string> => renderToText((await dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { bodyColumns: 62 })))!, 62).join('\n');
  const press = async (key: string): Promise<string> => {
    $.ui.press(key);
    await step(1);
    return text();
  };
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  await step(0);
  const open = () => dispatch('command.run', { command: 'cctop-pane', args: 'agents', origin: { kind: 'composer' } });
  await open();
  await step(0);
  const first = await text();
  assert.ok(first.includes('One helper failed in turn 11'), first);
  // `NO_COLOR` reached the bars.
  assert.ok(first.includes('▚▚▚') && !first.includes('agents-page'), first);
  assert.ok((await press('agents-page-do')).includes(FILLED));
  assert.deepEqual($.prompt.fills, ['/mcp']);
  assert.ok((await press(`agents-run-${RUN}`)).includes('back'));
  assert.ok((await press('agents-back')).includes('One helper failed'));
  assert.ok((await press('agents-list')).includes('0: agents'));
  assert.ok((await press(RUN)).includes('back'));
  assert.ok((await press('agents-back')).includes('0: agents'), 'back to the list');
  assert.ok((await press('agents-page-back')).includes('One helper failed'));
  // Another view and back, and a new open: the page again, no run.
  for (const again of ['view', 'open']) {
    await press('agents-list');
    await press(RUN);
    if (again === 'view') {
      await press('files');
      await press('agents');
    } else {
      await open();
      await step(1);
    }
    assert.ok((await text()).includes('One helper failed'), again);
  }
});
