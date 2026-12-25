import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import type { RenderElement, RenderNode } from 'claude-code';
import { fakeElements, fakeEngine, fakeOn, paneRender, type ProcessScript } from './harness';
import { register } from '../../plugin/hooks/pane';
import { OPTIONAL_VERBS, QUERY_VERBS, initialModel, needsRender, reduce, unsupportedVerbs, type Action, type Model } from '../../plugin/hooks/model';
import { wantedVerbs } from '../../plugin/hooks/poller';
import { FILLED, coachPageOf } from '../../plugin/hooks/views/coach-page';
import { PALETTES } from '../../plugin/hooks/views/overview-charts';
import { renderAdvisor } from '../../plugin/hooks/views/advisor';
import { advisorLayout, advisorPageOf, renderAdvisorPage, renderTips, type AdvisorActions, type AdvisorPage, type AdvisorPageInput } from '../../plugin/hooks/views/advisor-page';
import { renderToText } from './render';
import { fixture } from './fixture';

// The Advisor page (#93): the pages the TUI drew (advisor-rows.json, written by
// src/ui/advisor_page.rs beside its snapshots) drawn by the pane, the buttons
// it alone has, and every tip behind them.

const repo = join(__dirname, '..', '..', '..');
const presses = new Map<string, () => void>();
const el = fakeElements(presses);
const WIDTHS = [46, 50, 62, 80, 105, 190];
const NAMES = ['fresh', 'tokens', 'many', 'large', 'once', 'hour', 'turn', 'seconds', 'stop', 'none', 'nothing', 'snoozed', 'start', 'off', 'a', 'b', 'd'];
const LISTS = ['many', 'once', 'a'];
const HANDOFF = 'Write a short hand-off note to HANDOFF.md: goal, decisions, open items, next step.';
const NEXT = 'Next: ask for a hand-off note, then type /clear.';

const TUI = (): Record<string, unknown> => fixture('advisor-rows');
const page = (name: string): AdvisorPage => advisorPageOf(TUI()[name])!;
/** The rows of a TUI snapshot. */
const snapshot = (name: string): string[] =>
  readFileSync(join(repo, 'src', 'ui', 'snapshots', `cctop__ui__advisor_page__tests__advisor_${name}.snap`), 'utf8').split('\n---\n').slice(1).join('\n---\n').replace(/\n$/, '').split('\n');

const quiet: AdvisorActions = { press: () => undefined, snooze: () => undefined, show: () => undefined };
type Drawn = { tree: RenderElement; lines: string[] };
function drawn(render: typeof renderAdvisorPage, p: AdvisorPage, columns: number, more: Partial<AdvisorPageInput>): Drawn {
  presses.clear();
  const tree = render(p, columns, { el, palette: 'dark', actions: quiet, ...more });
  return { tree, lines: renderToText(tree, columns) };
}
const draw = (p: AdvisorPage, columns: number, more: Partial<AdvisorPageInput> = {}): Drawn => drawn(renderAdvisorPage, p, columns, more);
const drawTips = (p: AdvisorPage, columns: number, more: Partial<AdvisorPageInput> = {}): Drawn => drawn(renderTips, p, columns, more);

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
const keys = (tree: RenderElement): unknown[] => all(tree, 'Button').map((b) => b.props?.key);
const trimmed = (rows: string[]): string[] => rows.join('\n').trimEnd().split('\n').map((r) => r.trimEnd());
const isButtons = (row: string): boolean => /\bSnooze\b/.test(row) || /^ *(Put .*in the box|Copy the (rule|setting)|Open (the )?agents( view)?) *$/.test(row);
const flat = (rows: string[]): string => rows.join(' ').replace(/[▎·]/g, ' ').replace(/\s+/g, ' ');

test("the page is the TUI's, row for row, at every width of its snapshots", () => {
  assert.deepEqual(Object.keys(TUI()), NAMES);
  for (const name of NAMES) {
    for (const columns of WIDTHS) {
      const p = page(name);
      const at = `${name} at ${columns}`;
      const want = trimmed(snapshot(`page_${name}_${columns}`));
      // Where nothing can be pressed there is no button.
      const plain = draw(p, columns, { actions: undefined });
      assert.deepEqual(trimmed(plain.lines), want, `${at}, plain`);
      assert.deepEqual(keys(plain.tree), [], at);
      // With them: the buttons and the row under them more, and the `›`.
      const { lines } = draw(p, columns);
      const l = advisorLayout(p, columns);
      const from = l.form === 'beside' ? 1 + l.left + 3 : 0;
      const right = lines.map((r) => r.slice(from).replace(/ *›$/, '').trimEnd());
      const first = right.findIndex(isButtons);
      assert.equal(first === -1, p.tip === null, at);
      if (first >= 0) {
        const last = right.findLastIndex(isButtons);
        assert.equal(right[last + 1], '', at);
        right.splice(first, last - first + 2);
      }
      assert.deepEqual(trimmed(right), trimmed(want.map((r) => r.slice(from))), at);
      if (from > 0) assert.deepEqual(trimmed(lines.map((r) => r.slice(0, from))), trimmed(want.map((r) => r.slice(0, from))), `${at}, left`);
    }
  }
});

test("the list is the TUI's, row for row, and has the way back", () => {
  for (const name of LISTS) {
    for (const columns of WIDTHS) {
      const p = page(name);
      const at = `${name} at ${columns}`;
      const want = trimmed(snapshot(`list_${name}_${columns}`));
      const plain = drawTips(p, columns, { actions: undefined }).lines;
      assert.match(plain[0]!, /^─── every tip ─+ 0: advisor ───$/, at);
      assert.deepEqual(trimmed(plain.slice(1)), want, `${at}, plain`);
      const { lines, tree } = drawTips(p, columns);
      assert.deepEqual(trimmed(lines.slice(1).filter((r) => !isButtons(r))), want, at);
      for (const [i, t] of p.tips.entries()) {
        assert.equal(keys(tree).includes(`advisor-tip-${i}-do`), t.button !== null, at);
        assert.ok(keys(tree).includes(`advisor-tip-${i}-snooze`), at);
      }
    }
  }
});

test('the drawing at 62 columns', () => {
  const { lines, tree } = draw(page('fresh'), 62);
  assert.equal(lines.length, 24, lines.join('\n'));
  assert.equal(lines[1], ' about');
  assert.equal(lines[5], ' ▄▄▄▄██    ██        ██  ██    ██     less per turn');
  assert.equal(lines[19], ` ${NEXT}`);
  assert.match(lines[21]!, /^ +Put the prompt in the box +Snooze *$/);
  assert.equal(lines[23], ` Later: compact with a focus at the next stop${' '.repeat(15)}›`);
  assert.deepEqual(keys(tree), ['advisor-page-do', 'advisor-page-snooze', 'advisor-page-rest']);
  const row = all(tree, 'Button').at(-1)!;
  assert.equal(String(row.props?.label).length, 60);
});

const base = (more: Action[] = []): Model => [{ type: 'binary', binary: 'present' } as Action, ...more].reduce(reduce, { ...initialModel(), view: 'advisor' as const, open: true });
const modelOf = (answer: unknown, more: Action[] = []): Model => base([{ type: 'verbs', verbs: [...QUERY_VERBS], isRoundSupported: true }, { type: 'query', verb: 'advisor-page', data: answer }, ...more]);

/** The Advisor view of a model, with what its presses did. */
function view(model: Model, columns: number): Drawn & { did: string[] } {
  const did: string[] = [];
  const actions: AdvisorActions = { press: (b) => void did.push(`${b.kind} ${b.text}`), snooze: (rule) => void did.push(`snooze ${rule}`), show: (body) => void did.push(`show ${body}`) };
  presses.clear();
  const tree = renderAdvisor(model, el, columns, { el: el as never, actions });
  return { lines: renderToText(tree, columns), tree, did };
}

test("the button does the tip's one action and never sends; no button names a key", () => {
  const raw = TUI().fresh as { tip: object };
  const tipWith = (button: unknown): unknown => ({ ...raw, tip: { ...raw.tip, button } });
  for (const [kind, label] of [['fill', 'Put the prompt in the box'], ['copy_rule', 'Copy the rule'], ['copy_setting', 'Copy the setting'], ['agents', 'Open the agents view']] as const) {
    const { did, tree } = view(modelOf(tipWith({ label, short: 'x', kind, text: 'some text' })), 80);
    assert.ok(all(tree, 'Button').some((b) => b.props?.label === label));
    presses.get('advisor-page-do')!();
    presses.get('advisor-page-snooze')!();
    assert.deepEqual(did, [`${kind} some text`, 'snooze A23']);
  }
  assert.deepEqual(keys(view(modelOf(tipWith(undefined)), 80).tree), ['advisor-page-snooze', 'advisor-page-rest']);
  for (const columns of [30, ...WIDTHS]) {
    const model = modelOf(TUI().fresh);
    const { tree, lines } = view(model, columns);
    for (const b of all(tree, 'Button').filter((x) => x.props?.key !== 'advisor-page-rest')) {
      assert.equal(b.props?.hotkey, undefined);
      assert.doesNotMatch(String(b.props?.label), /^\W*\w\W/);
    }
    // The row under them says that it is in the box, and nothing moves.
    const after = view(reduce(model, { type: 'coach.filled', text: HANDOFF }), columns).lines;
    assert.equal(after.length, lines.length);
    assert.ok(after.some((l) => l.includes('✓ In your prompt box')), `${columns}`);
    assert.deepEqual(view(reduce(model, { type: 'coach.filled', text: 'something else' }), columns).lines, lines);
  }
});

test('every tip is one press away, with its evidence', () => {
  for (const name of NAMES) {
    const p = page(name);
    for (const columns of [30, ...WIDTHS, 200]) {
      const at = `${name} at ${columns}`;
      const model = modelOf(TUI()[name]);
      const { did } = view(model, columns);
      assert.equal(presses.has('advisor-page-rest'), p.tip !== null, at);
      if (p.tip === null) continue;
      presses.get('advisor-page-rest')!();
      assert.deepEqual(did, ['show list'], at);
      const listed = view(reduce(model, { type: 'advisor.body', body: 'list' }), columns);
      const said = flat(listed.lines);
      for (const t of p.tips) for (const x of [t.title, t.foot, ...t.evidence, t.prompt ?? '']) assert.ok(columns < 62 || said.includes(flat([x]).trim()), `${at}: ${x}\n${said}`);
      for (const n of p.notes) assert.ok(said.includes(n), at);
      presses.get('advisor-page-back')!();
      assert.deepEqual(listed.did, ['show page'], at);
    }
  }
  // Once the last one is gone there is no list, whatever was open.
  const gone = view(modelOf(TUI().nothing, [{ type: 'advisor.body', body: 'list' }]), 62);
  assert.equal(gone.lines[1], ' Nothing to save right now');
});

test('nothing to save, the coach is off, no turn yet: the words, and nothing to press', () => {
  for (const [name, words, bars] of [['nothing', 'Nothing to save right now', 1], ['off', 'The coach is off for this session', 0], ['start', 'turn 1 has not started yet', 0]] as const) {
    for (const columns of WIDTHS) {
      const { lines, tree } = view(modelOf(TUI()[name]), columns);
      assert.equal(lines[columns < 60 ? 0 : 1], ` ${words}`, name);
      assert.equal(lines.filter((l) => l.includes('Your last turn')).length, bars, name);
      assert.equal(lines.some((l) => l.includes('█')), bars > 0, name);
      assert.deepEqual(keys(tree), [], name);
    }
  }
});

test('under 60, stacked, beside from 100: never wider than the pane', () => {
  for (const name of NAMES) {
    for (let columns = 20; columns <= 200; columns++) {
      for (const { lines } of [draw(page(name), columns), drawTips(page(name), columns)]) {
        for (const row of lines) assert.ok([...row].length <= Math.max(columns, 32), `${name} at ${columns}: ${row}`);
      }
      for (const row of draw(page(name), columns).lines) assert.ok([...row].length <= columns, `${name} at ${columns}: ${row}`);
    }
  }
  const form = (name: string, columns: number): string => advisorLayout(page(name), columns).form;
  assert.deepEqual([59, 60, 99, 100].map((c) => form('fresh', c)), ['narrow', 'stacked', 'stacked', 'beside']);
  assert.equal(form('seconds', 100), 'stacked');
});

test('a short pane gives up blank rows and no words', () => {
  const whole = draw(page('fresh'), 62).lines;
  const words = whole.filter((l) => l !== '');
  for (const height of [whole.length, 20, 10]) {
    const { lines } = draw(page('fresh'), 62, { height });
    assert.deepEqual(lines.filter((l) => l !== ''), words);
    assert.equal(lines.length, Math.max(height, words.length));
  }
});

test('without colours both bars are told apart, and every colour is the palette\'s', () => {
  const { lines } = draw(page('fresh'), 62, { isMono: true });
  const bar = (i: number): number => lines[i]!.trim().match(/^█*/)![0].length;
  assert.deepEqual([bar(9), bar(14)], [60, 8], lines.join('\n'));
  assert.ok(lines[8]!.includes('Your last turn') && lines[13]!.includes('A turn after /clear'));
  for (const palette of ['dark', 'light'] as const) {
    const c = PALETTES[palette];
    const Button = (props: { children?: RenderNode[] }): RenderElement => ({ type: 'Box', props: {}, children: [props.children].flat() }) as unknown as RenderElement;
    const texts = (name: string, isMono = false) => all(draw(page(name), 62, { palette, isMono, el: { ...el, Button } as unknown as AdvisorPageInput['el'] }).tree, 'Text');
    const used = (name: string, prop: string, isMono = false): unknown[] => [...new Set(texts(name, isMono).map((t) => t.props?.[prop]).filter((x) => x !== undefined))].sort();
    assert.deepEqual(used('fresh', 'color'), [...new Set([c.fg, c.strong, c.accent, c.warn])].sort());
    assert.deepEqual(used('fresh', 'backgroundColor'), [...new Set([c.fg, c.strong, c.accent, c.track])].sort());
    // A turn that cost what it should is not in the colour of news.
    assert.deepEqual(used('nothing', 'color'), [c.sand]);
    assert.ok(used('none', 'color').includes(c.crit), 'a tip for now has the red mark, and says so');
  }
});

test('an older cctop keeps its list, and nothing is said of the page', () => {
  const verbs = QUERY_VERBS.filter((v) => !OPTIONAL_VERBS.includes(v));
  const old = base([{ type: 'verbs', verbs, isRoundSupported: true }, { type: 'query', verb: 'advice', data: fixture('advice-b') }]);
  const { lines } = view(old, 80);
  assert.ok(lines[0]!.startsWith('╭9 Advisor'), lines[0]);
  assert.ok(lines.some((l) => /▸ LATER\s+A10/.test(l)), lines.join('\n'));
  assert.equal(presses.size, 0);
  assert.deepEqual(unsupportedVerbs(old), []);
  assert.ok(!wantedVerbs(old).includes('advisor-page') && wantedVerbs(old).includes('advice'));
  // Swapped for an older one while the pane is open: what the newer one said goes.
  const swapped = [{ type: 'query', verb: 'advice', data: fixture('advice-b') } as Action, { type: 'verbs', verbs, isRoundSupported: true } as Action].reduce(reduce, modelOf(TUI().fresh));
  assert.deepEqual(view(swapped, 80).lines, lines);
  // An answer without a page is none.
  for (const odd of [undefined, null, [], {}, { bars: [1] }, 'x']) assert.equal(advisorPageOf(odd), null);
});

test('the page is asked for during a turn too, as the coach is; an unchanged one draws nothing', () => {
  const model = modelOf(TUI().fresh);
  const running = reduce(model, { type: 'turn.start', at: 1000 });
  assert.ok(wantedVerbs(model).includes('advisor-page') && wantedVerbs(model).includes('coach'));
  assert.equal(wantedVerbs(running).includes('advisor-page'), wantedVerbs(running).includes('coach'));
  assert.equal(needsRender(model, reduce(model, { type: 'advisor.body', body: 'page' })), false);
  assert.equal(needsRender(model, reduce(model, { type: 'advisor.body', body: 'list' })), true);
});

test('the list closes with its last tip: the next one opens on the page', () => {
  const open = reduce(modelOf(TUI().fresh), { type: 'advisor.body', body: 'list' });
  const answer = (data: unknown): Action => ({ type: 'query', verb: 'advisor-page', data });
  const round = (data: unknown): Action => ({ type: 'round', answers: { 'advisor-page': data }, answered: ['advisor-page'] }) as Action;
  for (const by of [answer, round]) {
    assert.equal(reduce(open, by(TUI().many)).advisorBody, 'list');
    const none = reduce(open, by(TUI().snoozed));
    assert.equal(none.advisorBody, 'page');
    assert.equal(reduce(none, by(TUI().fresh)).advisorBody, 'page');
  }
});

test('the coach and the advisor name one saving and one tip', () => {
  for (const name of ['fresh', 'b', 'd']) {
    const coach = coachPageOf(fixture(`coach-${name}`));
    const p = advisorPageOf(fixture(`advisor-page-${name}`));
    assert.ok(coach !== null && p !== null, name);
    if (coach.tip.rule === null) continue;
    assert.deepEqual([p.tip?.rule, p.tip?.title, p.tip?.side, p.tip?.button], [coach.tip.rule, coach.tip.title, coach.tip.side, coach.tip.button], name);
    if (coach.after !== null) assert.equal(p.number?.line.split(' ')[1], coach.after.words[1]!.replace(' less', ''));
  }
  assert.ok(coachPageOf(fixture('coach-fresh'))!.after !== null);
});

test("the page's row keys are metric ids", () => {
  const ids = new Set([...readFileSync(join(repo, 'docs', 'metrics.md'), 'utf8').matchAll(/<a id="([a-z0-9_]+)"><\/a>/g)].map((m) => m[1]));
  const own = new Set(['fresh', 'seconds', 'start'].flatMap((name) => all(draw(page(name), 62).tree)).map((n) => n.props?.key).filter((k): k is string => typeof k === 'string' && !k.startsWith('advisor-')));
  assert.deepEqual([...own].sort(), ['advice_saving', 'cost_after_clear']);
  for (const k of own) assert.ok(ids.has(k), k);
});

// -- the pane: what a press does ---------------------------------------------

const SESSION = 'fake-session';
const ok = (stdout: string) => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

test('in the pane: a press fills an empty box, opens every tip and comes back; a snoozed tip leaves the page', async () => {
  const asked = `cctop query advisor-page --session ${SESSION} --surface pane`;
  const process: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.12.0\n'),
    'cctop query --help': ok(`Commands:\n${QUERY_VERBS.map((v) => `  ${v}  x`).join('\n')}\n\nOptions:\n`),
  };
  for (const verb of QUERY_VERBS) process[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(verb === 'advisor-page' ? TUI().many : fixture(verb)));
  const snoozed = { ...(fixture('coach') as object), snooze: 'A23 snoozed for 5 turns' };
  process[`cctop query coach --snooze A23 --session ${SESSION} --surface pane`] = ok(JSON.stringify(snoozed));
  const $ = fakeEngine({ env: { HOME: '/home/user', NO_COLOR: '1' }, process });
  const { on, dispatch } = fakeOn($, { surface: { columns: 160, bodyColumns: 62 } });
  register(on, {});
  const step = async (ms: number): Promise<void> => {
    $.clock.tick(ms);
    for (let i = 0; i < 12; i++) await new Promise<void>((resolve) => setTimeout(resolve, 0));
  };
  const text = async (): Promise<string> => renderToText((await dispatch<RenderElement>('ui.render', paneRender('cctop', 160, { bodyColumns: 62 })))!, 62).join('\n');
  const press = async (key: string): Promise<string> => {
    $.ui.press(key);
    await step(1);
    return text();
  };
  await dispatch('session.start', { cwd: '/p', surface: 'terminal', isInteractive: false }, () => ({ cwd: '/p' }));
  await step(0);
  const open = () => dispatch('command.run', { command: 'cctop-pane', args: 'advisor', origin: { kind: 'composer' } });
  await open();
  await step(0);
  const first = await text();
  assert.ok(first.includes('≈$1.81 saved') && first.includes(NEXT), first);
  assert.ok((await press('advisor-page-do')).includes(FILLED));
  assert.deepEqual($.prompt.fills, [HANDOFF]);
  assert.ok((await press('advisor-page-rest')).includes('0: advisor'));
  assert.ok((await press('advisor-page-back')).includes(NEXT));
  // Another view and back, and a new open: the page again.
  for (const again of ['view', 'open']) {
    await press('advisor-page-rest');
    if (again === 'view') {
      await press('files');
      await press('advisor');
    } else {
      await open();
      await step(1);
    }
    assert.ok((await text()).includes(NEXT), again);
  }
  // The answer after the snooze is asked for at once.
  $.process.script[asked] = ok(JSON.stringify(TUI().stop));
  const after = await press('advisor-page-snooze');
  assert.ok(after.includes('◆ Run the tests now') && !after.includes(NEXT), after);
});
