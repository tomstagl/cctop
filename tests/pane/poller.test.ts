import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { ProcessRunResult, RenderElement } from 'claude-code';
import { fakeEngine, fakeOn, paneRender, type FakeEngine, type ProcessScript } from './harness';
// The engine as the tests see it: fullscreen at 160 columns, the pane docked 72 wide.
const SURFACE = { columns: 160, bodyColumns: 72 };
import { renderToText } from './render';
import { QUERY_FIXTURES, fixture } from './fixture';
import { failedBeforeAnswer, initialModel, needsRender, reduce, HIDDEN_VERBS, OPTIONAL_VERBS, QUERY_VERBS, type Model, type QueryVerb } from '../../plugin/hooks/model';
import { pollText, serveArgv, wantText, type Children } from '../../plugin/hooks/engine';
import { maxTurnsFor } from '../../plugin/hooks/views/overview-charts';
import { createPoller, hasColumns, hasRound, parseQueryVerbs, pollInterval, staleAfter, verbArgs, writeMarker, type PollerEngine } from '../../plugin/hooks/poller';
import { register } from '../../plugin/hooks/pane';

const T0 = Date.UTC(2026, 8, 12, 12, 0, 0);
const SESSION = 'fake-session';
const MARKER = `/home/user/.cctop/pane/${SESSION}.json`;

// `cctop query --help` as the 0.x binary prints it (the fixture generation
// binary); `advice` is dropped by tests that want an unsupported verb.
const HELP = `Print session metrics as JSON

Usage: cctop query [OPTIONS] <COMMAND>

Commands:
  summary   Session, context, tokens, cost, limits at a glance
  ledger    One row per turn
  dashboard The Console object: header, six cells, the act line, eight bodies
  overview  The overview: per chart a title, figure, verdict, chart spec, readouts and legend
  coach     The coach object: state line, four lights, the nudge, next, snoozed
  tools-page  The Tools page: what each turn's tools added, the largest results, what
                is still broken
  tools     Per-tool statistics and the largest results
  files     Files touched
  files-page  The Files page: read most often, changed most
  agents-page  The Agents page: what each turn's helpers cost, the team, workflow runs,
                 what runs in the background, servers that need you
  agents    Subagents, MCP servers, background tasks
  advisor-page  The Advisor page: what the best tip saves, its next step, and every tip
  advice    Ranked Advisor recommendations with explanations
  prefix    What rides on every request
  events-page  The Events page: when trouble began, what made it good, what is still open
  events    Event log
  help      Print this message or the help of the given subcommand(s)

Options:
      --session <SESSION>  Session id (or ≥ 8-char prefix), name, pid, or a fixture .jsonl path
  -h, --help               Print help
`;

const ok = (stdout: string): ProcessRunResult => ({ exitCode: 0, stdout, stderr: '', isStdoutTruncated: false, isStderrTruncated: false });

// The scripted answers of a present binary: `--version`, `--help` and each
// verb answered from its fixture.
function binaryScripts(help = HELP): Record<string, ProcessScript> {
  const scripts: Record<string, ProcessScript> = {
    'cctop --version': ok('cctop 0.9.0\n'),
    'cctop query --help': ok(help),
  };
  for (const verb of QUERY_FIXTURES) {
    scripts[`cctop query ${verb} --session ${SESSION} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  }
  return scripts;
}

const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));

// The verbs a round runs while the Overview's charts are not shown (the pane closed, another view): all but the overview's.
const POLLED = QUERY_VERBS.filter((v) => v !== 'overview');

// The queries spawned so far, `summary` alone or every verb.
function queries($: FakeEngine, verb?: string): string[][] {
  return $.process.calls.filter((argv) => argv[1] === 'query' && argv[2] !== '--help' && argv[2] !== 'config' && (verb === undefined || argv[2] === verb));
}

// The poller on its own: the model held by the test, the binary present.
function bootPoller(process: Record<string, ProcessScript> = binaryScripts(), from?: Model) {
  const $ = fakeEngine({ now: T0, process, env: { HOME: '/home/user' } });
  const engine: PollerEngine = { ...$, home: () => $.env.get('HOME') };
  let model: Model = from ?? reduce(initialModel(), { type: 'binary', binary: 'present' });
  const poller = createPoller(
    engine,
    () => model,
    (next) => {
      model = next;
    },
  );
  // The turn hooks as pane.tsx runs them: the clock read (a Promise) first.
  const busy = async () => {
    model = reduce(model, { type: 'turn.start', at: await $.clock.now() });
    poller.reschedule();
  };
  const idle = async () => {
    model = reduce(model, { type: 'turn.complete', at: await $.clock.now(), durationMs: 1, reason: 'answer' });
    poller.reschedule();
  };
  // Advances the clock in `step` slices so each due tick can settle before the next.
  const advance = async (ms: number, step = 1000) => {
    for (let left = ms; left > 0; left -= step) {
      $.clock.tick(Math.min(step, left));
      await settle();
    }
  };
  // The pane applying an answer outside the poller (a snooze's coach answer).
  const set = (next: Model) => {
    model = next;
  };
  return { $, poller, model: () => model, set, busy, idle, advance };
}

test('parseQueryVerbs keeps the known verbs of the Commands block', () => {
  assert.deepEqual(parseQueryVerbs(HELP), ['summary', 'dashboard', 'overview', 'coach', 'tools-page', 'tools', 'files-page', 'files', 'agents-page', 'agents', 'advisor-page', 'advice', 'events-page', 'events']);
  assert.deepEqual(parseQueryVerbs(HELP.replace(/^  advice .*\n/m, '')), ['summary', 'dashboard', 'overview', 'coach', 'tools-page', 'tools', 'files-page', 'files', 'agents-page', 'agents', 'advisor-page', 'events-page', 'events']);
  assert.deepEqual(parseQueryVerbs('nothing here'), []);
  // Nothing after the block counts, and unknown verbs are dropped.
  assert.deepEqual(parseQueryVerbs('Commands:\n  events  x\n  pane  y\n\nOptions:\n  summary\n'), ['events']);
});

test('a tick reads the verbs once, runs every verb in order and parses the JSON', async () => {
  const { $, poller, model } = bootPoller();
  await poller.tick();
  assert.deepEqual(
    $.process.calls.map((argv) => argv.slice(1, 3).join(' ')),
    ['query --help', ...POLLED.map((v) => `query ${v}`)],
  );
  for (const argv of queries($)) {
    assert.deepEqual(argv.slice(3), ['--session', SESSION, '--surface', 'pane']);
  }
  assert.deepEqual(model().verbs, [...QUERY_VERBS]);
  assert.equal(model().sessionId, SESSION);
  assert.deepEqual(model().query.summary, fixture('summary'));
  assert.equal((model().query.events as unknown[]).length, (fixture<unknown[]>('events')).length);
  assert.equal(model().queryAt, T0);
  assert.equal(model().stale, false);
  await poller.tick();
  assert.equal($.process.calls.filter((argv) => argv[2] === '--help').length, 2, '--help is read before the first round and after each later one');
});

test('cadence: 2 s while busy, 10 s idle, re-evaluated on each turn change', async () => {
  const { $, poller, busy, idle, advance } = bootPoller();
  poller.start();
  await settle();
  assert.equal(queries($, 'summary').length, 1, 'start runs a first tick');
  assert.equal($.clock.pending(), 1);

  await advance(9000);
  assert.equal(queries($, 'summary').length, 1, 'nothing before 10 s idle');
  await advance(1000);
  assert.equal(queries($, 'summary').length, 2, 'one tick at 10 s');
  await advance(10000);
  assert.equal(queries($, 'summary').length, 3);

  await busy();
  assert.equal($.clock.pending(), 1, 'the idle timer is replaced, not added to');
  await advance(6000);
  assert.equal(queries($, 'summary').length, 6, 'one tick per 2 s while busy');

  await idle();
  await advance(8000);
  assert.equal(queries($, 'summary').length, 6, 'back to 10 s once idle');
  await advance(2000);
  assert.equal(queries($, 'summary').length, 7);

  poller.stop();
  assert.equal($.clock.pending(), 0);
  await idle();
  await busy();
  assert.equal($.clock.pending(), 0, 'reschedule arms nothing once stopped');
  await advance(20000);
  assert.equal(queries($, 'summary').length, 7);
});

// The 0.12 binary: the same verbs and `round`.
const HELP_ROUND = HELP.replace('  coach ', '  round     Several verbs over one load, in one object\n  coach ');

const roundKey = (verbs: readonly string[]) => `cctop query round --verbs ${verbs.join(',')} --session ${SESSION} --surface pane`;

// A round's answer from the fixtures, `errors` taking the place of some.
function roundAnswer(verbs: readonly (typeof QUERY_FIXTURES)[number][], errors: Record<string, string> = {}): ProcessRunResult {
  const answers = Object.fromEntries(verbs.filter((v) => !(v in errors)).map((v) => [v, fixture(v)]));
  return ok(JSON.stringify({ schema: 1, answers, errors }));
}

function roundScripts(errors: Record<string, string> = {}): Record<string, ProcessScript> {
  return { ...binaryScripts(HELP_ROUND), [roundKey(POLLED)]: roundAnswer(POLLED, errors) };
}

test('hasRound: only a binary that lists the round has it', () => {
  assert.equal(hasRound(HELP_ROUND), true);
  assert.equal(hasRound(HELP), false);
  assert.deepEqual(parseQueryVerbs(HELP_ROUND), [...QUERY_VERBS], 'the round is not a verb of the pane');
});

// #77: `--columns` is a query-level option of a current binary; an older one
// has `--columns` only under `query coach`, whose help the pane never reads.
const HELP_COLUMNS = HELP.replace('  -h, --help ', '      --columns <COLUMNS>  The asker\'s width\n      --palette <PALETTE>  The background\n  -h, --help ');

test('hasColumns: only a query --help that lists --columns and --palette among its options', () => {
  assert.equal(hasColumns(HELP_COLUMNS), true);
  assert.equal(hasColumns(HELP), false);
  assert.equal(hasColumns(HELP.replace('  help      Print', '  columns   A verb named so\n  help      Print')), false, 'a verb named columns is no option');
  assert.equal(hasColumns(''), false);
  assert.equal(hasColumns(HELP_COLUMNS.replace(/ +--palette.*\n/, '')), false, 'a binary between #77 and #78 refuses --palette');
});

test('queryNow before the help was read reads it first, so the overview is asked with --columns', async () => {
  // A pane restored on the Overview asks for it before the first round read the help (#77).
  const scripts = binaryScripts(HELP_COLUMNS);
  const columns = `cctop query overview --session ${SESSION} --surface pane --max-turns 16 --columns 105 --palette dark`;
  scripts[columns] = ok(JSON.stringify({ charts: [] }));
  const from: Model = { ...reduce(initialModel(), { type: 'binary', binary: 'present' }), open: true, openedAt: T0, sessionId: SESSION, bodyColumns: 105 };
  const { $, poller } = bootPoller(scripts, from);
  poller.start();
  await poller.queryNow('overview');
  const asked = $.process.calls.map((a) => a.join(' ')).filter((c) => c.startsWith('cctop query'));
  assert.deepEqual(asked.slice(0, 2), ['cctop query --help', columns]);
});

test('verbArgs adds --columns beside --max-turns only when the binary lists it', () => {
  const base: Model = { ...initialModel(), bodyColumns: 105 };
  assert.deepEqual(verbArgs('overview', base), ['--max-turns', '16']);
  const columns = reduce(base, { type: 'verbs', verbs: [...QUERY_VERBS], isRoundSupported: true, isColumnsSupported: true });
  assert.equal(columns.isColumnsSupported, true);
  assert.deepEqual(verbArgs('overview', columns), ['--max-turns', '16', '--columns', '105', '--palette', 'dark']);
  assert.deepEqual(verbArgs('overview', { ...columns, palette: 'light' }).slice(-2), ['--palette', 'light']);
  for (const verb of QUERY_VERBS.filter((v) => v !== 'overview')) assert.deepEqual(verbArgs(verb, columns), [], verb);
  // The coach while its page shows (#88), from a binary that sends one; then the overview is not asked.
  const coach = { ...columns, view: 'coach' as const, open: true, query: { coach: { page: {} } } };
  assert.deepEqual(verbArgs('coach', coach), ['--columns', '105', '--palette', 'dark', '--body', 'coach']);
  for (const other of [{ isColumnsSupported: false }, { coachBody: 'why' as const }, { view: 'tools' as const }, { query: { coach: {} } }, { bodyColumns: 0 }]) {
    assert.deepEqual(verbArgs('coach', { ...coach, ...other }), [], JSON.stringify(other));
  }
  assert.deepEqual(verbArgs('overview', { ...columns, bodyColumns: null }), []);
  assert.deepEqual(verbArgs('overview', { ...columns, bodyColumns: 0 }), ['--max-turns', '1'], 'no --columns 0: the binary refuses it');
  // A verbs action that does not say keeps what the help said (a cut-off round falls back to single verbs).
  assert.equal(reduce(columns, { type: 'verbs', verbs: null, isRoundSupported: false }).isColumnsSupported, true);
});

test('with a binary that has it, a tick is one `query round` and the model equals the single verbs\'', async () => {
  const one = bootPoller(roundScripts());
  await one.poller.tick();
  assert.deepEqual(queries(one.$), [roundKey(POLLED).split(' ')]);
  const each = bootPoller();
  await each.poller.tick();
  assert.equal(queries(each.$).length, POLLED.length);
  assert.deepEqual(one.model().query, each.model().query);
  assert.equal(one.model().queryAt, T0);
  await one.poller.tick();
  assert.equal(queries(one.$).length, 2, 'one process a tick');
});

test('a round asks no advice during a turn, and the overview with its turns only while shown', async () => {
  const { $, poller, busy, model } = bootPoller(roundScripts());
  await busy();
  await poller.tick();
  assert.deepEqual(queries($).at(-1), roundKey(POLLED.filter((v) => v !== 'advice')).split(' '));

  const shown: Model = { ...reduce(initialModel(), { type: 'binary', binary: 'present' }), open: true, view: 'overview', placement: 'dock', bodyColumns: 72 };
  const pane = bootPoller(roundScripts(), shown);
  await pane.poller.tick();
  const argv = queries(pane.$)[0] ?? [];
  assert.equal(argv[4], QUERY_VERBS.join(','));
  assert.deepEqual(argv.slice(-2), verbArgs('overview', shown));
  assert.equal(argv.at(-2), '--max-turns');
  assert.ok(model().query.summary === undefined, 'no answer was scripted for the busy round');
});

test('one failing verb keeps its previous data; the others of the round are applied', async () => {
  const { $, poller, model, advance } = bootPoller(roundScripts());
  await poller.tick();
  const tools = model().query.tools;
  const files = model().query.files;
  // Tools fails; files answers something new (an unchanged answer is not applied again, #73).
  const round = JSON.parse(roundAnswer(POLLED, { tools: 'panicked' }).stdout) as { answers: Record<string, unknown> };
  round.answers.files = { ...(round.answers.files as Record<string, unknown>), moved: true };
  $.process.script[roundKey(POLLED)] = ok(JSON.stringify(round));
  await advance(5000);
  await poller.tick();
  await poller.tick();
  assert.equal(model().query.tools, tools, 'the same object: not replaced');
  assert.notEqual(model().query.files, files, 'a new answer');
  assert.equal((model().query.files as { moved?: boolean }).moved, true);
  assert.deepEqual(model().queryErrors, { tools: 'panicked' }, 'the failed verb is named in the model');
  assert.equal(model().queryAt, T0 + 5000, 'the others answered: the round counts for them');
  assert.deepEqual($.ui.logs.filter((l) => l.includes('failed')), ['cctop: query tools failed: panicked'], 'logged once');
  await advance(40000);
  assert.equal(model().stale, false, 'eight verbs answering are not stale');
  $.process.script[roundKey(POLLED)] = roundAnswer(POLLED);
  await poller.tick();
  assert.deepEqual(model().queryErrors, {}, 'an answer clears the failure');
});

test('a round that fails as a whole keeps every figure, is logged once and is not asked verb by verb', async () => {
  const { $, poller, model } = bootPoller(roundScripts());
  await poller.tick();
  const before = model().query;
  $.process.script[roundKey(POLLED)] = new Error('timed out');
  await poller.tick();
  await poller.tick();
  assert.equal(model().query, before);
  assert.ok(queries($).every((argv) => argv[2] === 'round'));
  assert.equal($.ui.logs.filter((l) => l.includes('query round failed')).length, 1);
});

test('a first round that fails as a whole names every verb it asked, so no view keeps waiting', async () => {
  const scripts = roundScripts();
  scripts[roundKey(POLLED)] = new Error('timed out');
  const { $, poller, model } = bootPoller(scripts);
  await poller.tick();
  assert.deepEqual(Object.keys(model().queryErrors), [...POLLED], 'each view says its query failed');
  for (const verb of POLLED) assert.equal(failedBeforeAnswer(model(), verb), `cctop query ${verb} failed`);
  assert.equal($.ui.logs.filter((l) => l.includes('failed')).length, 1, 'logged once, as the round');
  $.process.script[roundKey(POLLED)] = roundAnswer(POLLED);
  await poller.tick();
  assert.deepEqual(model().queryErrors, {});
  // A later whole failure keeps the figures and names no verb: the stale footer covers it.
  $.process.script[roundKey(POLLED)] = new Error('timed out');
  await poller.tick();
  assert.deepEqual(model().queryErrors, {});
});

test('a binary swapped for one without the round while the pane is open: the next tick asks verb by verb', async () => {
  const { $, poller, model } = bootPoller(roundScripts());
  await poller.tick();
  assert.equal(model().isRoundSupported, true);
  // The older binary: no `round` in its help, and clap refuses the word.
  $.process.script['cctop query --help'] = ok(HELP);
  $.process.script[roundKey(POLLED)] = { exitCode: 2, stdout: '', stderr: "error: unrecognized subcommand 'round'", isStdoutTruncated: false, isStderrTruncated: false };
  await poller.tick();
  await poller.tick();
  assert.equal(model().isRoundSupported, false);
  assert.deepEqual(queries($).map((argv) => argv[2]), ['round', 'round', ...POLLED]);
  assert.deepEqual(model().query.summary, fixture('summary'));
  assert.deepEqual(model().queryErrors, {});
});

test('a round longer than the engine hands over: one process a verb from the next tick on', async () => {
  const scripts = roundScripts();
  scripts[roundKey(POLLED)] = { ...ok('{"schema":1,"ans'), isStdoutTruncated: true };
  const { $, poller, model } = bootPoller(scripts);
  await poller.tick();
  assert.equal(model().isRoundSupported, false);
  await poller.tick();
  assert.deepEqual(queries($).map((argv) => argv[2]), ['round', ...POLLED]);
  assert.deepEqual(model().query.summary, fixture('summary'));
  assert.deepEqual(model().verbs, [...QUERY_VERBS]);
});

test('an answer that was cut off says nothing of the verbs', async () => {
  // `--help` fails: the pane asks without knowing the verbs, after a round it knew.
  const scripts = roundScripts();
  const { $, poller, model } = bootPoller(scripts);
  await poller.tick();
  $.process.script[roundKey(POLLED)] = new Error('timed out');
  await poller.tick();
  assert.equal(model().verbs, null);
  $.process.script['cctop query --help'] = new Error('timed out');
  const asked = POLLED.filter((v) => !OPTIONAL_VERBS.includes(v));
  $.process.script[roundKey(asked)] = { ...ok('{"schema":1,"ans'), isStdoutTruncated: true };
  await poller.tick();
  assert.equal(model().verbs, null, 'not the round\'s own list');
  assert.equal(model().isRoundSupported, false);
  // Read later: the verbs are known, and the round that did not fit is not asked again.
  $.process.script['cctop query --help'] = ok(HELP_ROUND);
  await poller.tick();
  assert.deepEqual(model().verbs, [...QUERY_VERBS]);
  assert.equal(model().isRoundSupported, false);
});

test('a round that was cut off keeps rounds off for this binary, not for the next one', async () => {
  const scripts = roundScripts();
  scripts[roundKey(POLLED)] = { ...ok('{"schema":1,"ans'), isStdoutTruncated: true };
  const { $, poller, model } = bootPoller(scripts);
  await poller.tick();
  await poller.tick();
  await poller.tick();
  assert.equal(model().isRoundSupported, false, 'the same help says nothing new');
  Object.assign($.process.script, roundScripts(), { 'cctop query --help': ok(`${HELP_ROUND}\n  --more`) });
  await poller.tick();
  assert.equal(model().isRoundSupported, true);
  const before = queries($).length;
  await poller.tick();
  assert.deepEqual(queries($).slice(before).map((argv) => argv[2]), ['round']);
});

test('a binary swapped for one with the round while the pane is open: rounds from the tick after the next', async () => {
  const { $, poller, model } = bootPoller(binaryScripts());
  await poller.tick();
  assert.equal(model().isRoundSupported, false);
  Object.assign($.process.script, roundScripts());
  await poller.tick();
  assert.equal(model().isRoundSupported, true);
  const before = queries($).length;
  await poller.tick();
  assert.deepEqual(queries($).slice(before).map((argv) => argv[2]), ['round']);
});

test('a round answered after the session rotated or the poller stopped is dropped', async () => {
  for (const change of ['rotate', 'stop'] as const) {
    let answer: (r: ProcessRunResult) => void = () => {};
    const scripts = roundScripts();
    scripts[roundKey(POLLED)] = () => new Promise<ProcessRunResult>((resolve) => { answer = resolve; });
    const { $, poller, model } = bootPoller(scripts);
    poller.start();
    await settle();
    if (change === 'rotate') {
      $.session.scripted.id = 'next-session';
      await poller.sync();
    } else poller.stop();
    answer(roundAnswer(POLLED));
    await settle();
    assert.deepEqual(model().query, {}, change);
    poller.stop();
  }
});

test('a slow summary blocks further ticks: one process at a time, no overlap', async () => {
  const scripts = binaryScripts();
  scripts[`cctop query summary --session ${SESSION} --surface pane`] = () => new Promise<ProcessRunResult>(() => {});
  const { $, poller, busy, advance, model } = bootPoller(scripts);
  await busy();
  poller.start();
  await settle();
  assert.equal(queries($).length, 1, 'summary started');
  await advance(20000);
  assert.equal(queries($).length, 1, 'no second summary and no tools while it hangs');
  const skipped = poller.tick();
  await skipped;
  assert.equal(queries($).length, 1, 'an explicit tick while one runs is skipped');
  await advance(12000);
  assert.equal(model().stale, true, 'a hung query still turns the pane stale after 30 s');
});

test('a failed or non-JSON call keeps the previous data; stale after 30 s of failures', async () => {
  const { $, poller, advance, model } = bootPoller();
  poller.start();
  await settle();
  const summary = model().query.summary;
  const tools = model().query.tools;
  assert.ok(summary !== undefined && tools !== undefined);

  // The fake copies the scripts at construction: later answers go through `$.process.script`.
  const scripts = $.process.script;
  scripts[`cctop query summary --session ${SESSION} --surface pane`] = ok('not json {');
  scripts[`cctop query tools --session ${SESSION} --surface pane`] = { exitCode: 2, stdout: '', stderr: 'no such session', isStdoutTruncated: false, isStderrTruncated: false };
  scripts[`cctop query files --session ${SESSION} --surface pane`] = new Error('spawn failed');
  await advance(10000);
  assert.deepEqual(model().query.summary, summary, 'non-JSON keeps the previous summary');
  assert.deepEqual(model().query.tools, tools, 'a non-zero exit keeps the previous tools');
  assert.deepEqual(Object.keys(model().queryErrors).sort(), ['files', 'summary', 'tools'], 'each failed verb is named');
  assert.equal(model().queryErrors.tools, 'exit 2: no such session');
  assert.equal(model().queryErrors.files, 'spawn failed');
  assert.equal(model().queryAt, T0 + 10000, 'the other verbs answered');
  await advance(30000);
  assert.equal(model().stale, false, 'not stale while other verbs answer');
  assert.equal($.ui.logs.filter((l) => l.includes('query summary failed')).length, 1, 'each failure logged once');

  // Every verb fails: stale 30 s after the last answer.
  for (const verb of QUERY_FIXTURES) scripts[`cctop query ${verb} --session ${SESSION} --surface pane`] = new Error('spawn failed');
  await advance(10000);
  assert.equal(model().queryAt, T0 + 40000, 'the last tick in which a verb answered');
  await advance(20000);
  assert.equal(model().stale, false, 'exactly 30 s is not older than 30 s');
  await advance(10000);
  assert.equal(model().stale, true, 'stale once the last answer is older than 30 s');

  Object.assign(scripts, binaryScripts());
  await advance(10000);
  assert.equal(model().stale, false, 'a success clears stale');
  assert.equal(model().queryAt, T0 + 90000);
  assert.deepEqual(model().queryErrors, {}, 'and the failures');
});

test('an unsupported verb is never called', async () => {
  const { $, poller, model } = bootPoller(binaryScripts(HELP.replace(/^  advice .*\n/m, '')));
  await poller.tick();
  assert.deepEqual(model().verbs, ['summary', 'dashboard', 'overview', 'coach', 'tools-page', 'tools', 'files-page', 'files', 'agents-page', 'agents', 'advisor-page', 'events-page', 'events']);
  assert.equal(queries($, 'advice').length, 0);
  assert.equal(model().query.advice, undefined);
  assert.equal(model().stale, false);
  assert.equal(model().queryAt, T0, 'the tick counts as successful without it');
});

test('a binary that is not present spawns no query', async () => {
  const { $, poller, model } = bootPoller(binaryScripts(), initialModel());
  await poller.tick();
  assert.equal(model().binary, 'unknown');
  assert.equal($.process.calls.length, 0);
  poller.start();
  await settle();
  assert.equal($.process.calls.length, 0);
  poller.stop();
});

test('every tick refreshes the marker file', async () => {
  const { $, poller, advance, model } = bootPoller();
  await poller.tick();
  const first = JSON.parse($.fs.files.get(MARKER) ?? 'null') as Record<string, unknown>;
  assert.equal(first.sessionId, SESSION);
  assert.equal(first.heartbeatAt, new Date(T0).toISOString());
  assert.equal(first.open, false);
  poller.start();
  await advance(10000);
  const second = JSON.parse($.fs.files.get(MARKER) ?? 'null') as Record<string, unknown>;
  assert.equal(second.heartbeatAt, new Date(T0 + 10000).toISOString());
  // Without a session id there is nothing to name the file after.
  $.fs.files.clear();
  await writeMarker({ ...$, home: () => $.env.get('HOME') }, { ...model(), sessionId: null });
  assert.equal($.fs.files.size, 0);
  // Nor with one that is not a plain name.
  for (const sessionId of ['../../escape', 'a/b', '..', 'x.y', 'a\n', '']) {
    await writeMarker({ ...$, home: () => $.env.get('HOME') }, { ...model(), sessionId });
    assert.equal($.fs.files.size, 0, JSON.stringify(sessionId));
  }
});

// Through the hooks: session.start detects the binary after `next(e)`, the
// poller runs while the pane is open and follows the turn state.
function bootHooks(process: Record<string, ProcessScript>) {
  const $ = fakeEngine({ now: T0, process, env: { HOME: '/home/user' } });
  const { on, dispatch } = fakeOn($, { surface: SURFACE });
  register(on, {});
  const start = () =>
    dispatch('session.start', { cwd: '/home/user/project', surface: 'terminal', isInteractive: true }, () => ({
      cwd: '/home/user/project',
    }));
  const open = () => dispatch('command.run', { command: 'cctop-pane', args: '', origin: 'person' });
  const turnStart = () => dispatch('turn.start', { text: 'hi', turnId: 't1' }, () => ({ turnId: 't1' }));
  const turnComplete = () =>
    dispatch(
      'turn.complete',
      { answer: 'ok', durationMs: 2900, isAborted: false, turnId: 't1', reason: 'answer' },
      () => ({ text: 'ok' }),
    );
  const render = async (columns = 80, placement: 'dock' | 'inline' = 'dock') =>
    renderToText(await dispatch<RenderElement>('ui.render', paneRender('cctop', columns, { placement })), columns);
  return { $, start, open, turnStart, turnComplete, render };
}

test('binary: missing shows the install hint and never spawns a query', async () => {
  const { $, start, open, turnStart, render } = bootHooks({ 'cctop --version': new Error('ENOENT') });
  await start();
  assert.deepEqual($.process.calls, [['cctop', '--version']]);
  await settle();
  await open();
  await turnStart();
  $.clock.tick(30000);
  await settle();
  assert.deepEqual($.process.calls, [['cctop', '--version']], 'no query without the binary');
  const rows = await render(80);
  assert.ok(rows.some((r) => r === 'needs the cctop binary: brew install tomstagl/tap/cctop'), JSON.stringify(rows));
});

test('a non-zero --version counts as missing too', async () => {
  const { $, start, open, render } = bootHooks({ 'cctop --version': { exitCode: 1, stdout: '', stderr: 'bad', isStdoutTruncated: false, isStderrTruncated: false } });
  await start();
  await settle();
  await open();
  $.clock.tick(30000);
  await settle();
  assert.equal(queries($).length, 0);
  assert.ok((await render(80)).some((r) => r.startsWith('needs the cctop binary')));
});

test('binary: present polls while the pane is open, at the cadence of the turn', async () => {
  const { $, start, open, turnStart, turnComplete, render } = bootHooks(binaryScripts());
  await start();
  assert.deepEqual($.process.calls, [['cctop', '--version']], '--version runs with session.start');
  await settle();
  assert.equal(queries($).length, 0, 'nothing is polled while the pane is closed');
  await open();
  await settle();
  assert.equal(queries($, 'summary').length, 1, 'opening the pane runs the first tick');
  assert.ok($.fs.files.has(MARKER));
  await turnStart();
  for (let i = 0; i < 3; i++) {
    $.clock.tick(2000);
    await settle();
  }
  assert.equal(queries($, 'summary').length, 4, 'every 2 s while busy');
  await turnComplete();
  await settle();
  for (let i = 0; i < 9; i++) {
    $.clock.tick(1000);
    await settle();
  }
  assert.equal(queries($, 'summary').length, 4, 'nothing before 10 s idle');
  $.clock.tick(1000);
  await settle();
  assert.equal(queries($, 'summary').length, 5);
  const rows = await render(80);
  assert.ok(!rows.some((r) => r.includes('needs the cctop binary')));
  assert.ok(!rows.some((r) => r.includes('unsupported')));
});

test('the pane names each unsupported verb', async () => {
  const { start, open, render } = bootHooks(binaryScripts(HELP.replace(/^  advice .*\n/m, '')));
  await start();
  await settle();
  await open();
  await settle();
  const rows = await render(80);
  assert.ok(rows.some((r) => r === 'advice: unsupported by this cctop version'), JSON.stringify(rows));
  assert.ok(!rows.some((r) => r.startsWith('events:')));
});

test('a failed verb is named under the view, and a pane whose other verbs answer is not stale', async () => {
  const scripts = binaryScripts();
  scripts[`cctop query files --session ${SESSION} --surface pane`] = { exitCode: 1, stdout: '', stderr: 'cctop: injected\nsecond line', isStdoutTruncated: false, isStderrTruncated: false };
  const { $, start, open, render } = bootHooks(scripts);
  await start();
  await settle();
  await open();
  await settle();
  $.clock.tick(40000);
  await settle();
  const rows = await render(80);
  assert.ok(rows.some((r) => r === 'files: query failed · exit 1: cctop: injected'), JSON.stringify(rows));
  assert.ok(!rows.some((r) => r.includes('stale')), JSON.stringify(rows));
  assert.ok(!rows.some((r) => r.startsWith('summary:')));
});

// Issue #2: `/clear` gives the session a new id under the running pane, the
// registry entry is rewritten, and every `cctop query --session <old id>`
// exits 2 with "no session matches"; no session.start announces the change.
const NEXT = 'next-session';
const NEXT_MARKER = `/home/user/.cctop/pane/${NEXT}.json`;
const NO_MATCH: ProcessRunResult = { exitCode: 2, stdout: '', stderr: `cctop: no session matches "${SESSION}"`, isStdoutTruncated: false, isStderrTruncated: false };

// The binary after a `/clear`: the old id is unknown to it, the new one answers.
function rotatedScripts(): Record<string, ProcessScript> {
  const scripts = binaryScripts();
  for (const verb of QUERY_FIXTURES) {
    scripts[`cctop query ${verb} --session ${SESSION} --surface pane`] = NO_MATCH;
    scripts[`cctop query ${verb} --session ${NEXT} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  }
  return scripts;
}

const readMarker = ($: FakeEngine, path: string) => JSON.parse($.fs.files.get(path) ?? 'null') as Record<string, unknown> | null;

test('a rotated session id: the next tick follows it, swaps the markers and drops the old data', async () => {
  const scripts = binaryScripts();
  scripts[`cctop query tools --session ${SESSION} --surface pane`] = { exitCode: 1, stdout: '', stderr: 'broken', isStdoutTruncated: false, isStderrTruncated: false };
  const from: Model = { ...reduce(initialModel(), { type: 'binary', binary: 'present' }), open: true, openedAt: T0 };
  const { $, poller, advance, model } = bootPoller(scripts, from);
  poller.start();
  await settle();
  assert.equal(model().sessionId, SESSION);
  assert.equal(readMarker($, MARKER)?.open, true);
  assert.equal($.ui.logs.filter((l) => l.includes('query tools failed')).length, 1);

  // `/clear`: the engine serves the new id, the binary forgets the old one
  // and its tools verb is broken as well.
  $.session.scripted.id = NEXT;
  Object.assign($.process.script, rotatedScripts());
  $.process.script[`cctop query tools --session ${NEXT} --surface pane`] = { exitCode: 1, stdout: '', stderr: 'broken', isStdoutTruncated: false, isStderrTruncated: false };
  await advance(10000);
  assert.equal(model().sessionId, NEXT);
  assert.ok($.ui.logs.some((l) => l === `cctop: session ${SESSION} rotated to ${NEXT}: following it`), JSON.stringify($.ui.logs));
  const old = readMarker($, MARKER);
  assert.equal(old?.open, false, 'the old id is not where the pane is open');
  assert.equal(old?.sessionId, SESSION);
  assert.equal(old?.heartbeatAt, new Date(T0 + 10000).toISOString());
  const next = readMarker($, NEXT_MARKER);
  assert.equal(next?.open, true, 'the new id is');
  assert.equal(next?.sessionId, NEXT);
  assert.equal(next?.loaded, true);
  assert.equal(next?.openedAt, new Date(T0).toISOString(), 'the pane was not reopened');
  // Open on the Overview's charts: the round reads the overview too.
  const tick2 = queries($).slice(QUERY_VERBS.length);
  assert.equal(tick2.length, QUERY_VERBS.length, 'the same round queried the new id');
  assert.ok(tick2.every((argv) => argv[4] === NEXT), JSON.stringify(tick2));
  assert.ok(!$.ui.logs.some((l) => l.includes('no session matches')), 'the old id is never queried again');
  assert.equal($.process.calls.filter((argv) => argv[2] === '--help').length, 2, 'the verbs are the binary’s, not the session’s: read as without a rotation');
  assert.deepEqual(model().query.summary, fixture('summary'));
  assert.equal(model().stale, false);
  // The new session's failures are its own: logged once again.
  assert.equal($.ui.logs.filter((l) => l.includes('query tools failed')).length, 2);
  await advance(10000);
  assert.equal($.ui.logs.filter((l) => l.includes('query tools failed')).length, 2);
});

test('a query answered after the session rotated is discarded; stale is judged from the rotation', async () => {
  let answer: (r: ProcessRunResult) => void = () => {};
  const scripts = binaryScripts();
  scripts[`cctop query summary --session ${SESSION} --surface pane`] = () => new Promise<ProcessRunResult>((resolve) => (answer = resolve));
  for (const verb of QUERY_FIXTURES) scripts[`cctop query ${verb} --session ${NEXT} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  const { $, poller, advance, model } = bootPoller(scripts);
  poller.start();
  await settle();
  assert.equal(queries($).length, 1, 'summary hangs');
  await advance(40000);
  assert.equal(model().stale, true);

  // `/clear` while it hangs, noticed by a turn (pane.tsx calls sync).
  $.session.scripted.id = NEXT;
  assert.equal(await poller.sync(), true);
  assert.equal(await poller.sync(), false, 'a second look finds nothing new');
  assert.equal(model().sessionId, NEXT);
  assert.equal(model().stale, false, 'the new session has had no time to go stale');
  // The old session's summary arrives late: the round goes on with the old
  // id and every answer is dropped, without a failure logged.
  answer(ok(JSON.stringify({ session: { model: 'old' } })));
  await settle();
  assert.equal(model().query.summary, undefined, 'the old session’s answer is not the new one’s');
  assert.deepEqual(model().query, {});
  assert.ok(!$.ui.logs.some((l) => l.includes('failed')), JSON.stringify($.ui.logs));
  assert.equal(model().stale, false);
  // The next round queries the new id and fills the model.
  await poller.tick();
  assert.deepEqual(model().query.summary, fixture('summary'));
  assert.ok(queries($).slice(-POLLED.length).every((argv) => argv[4] === NEXT));
});

test('an answer to a query begun before a stop is dropped: the next start\'s first answers are fresh', async () => {
  let answer: (r: ProcessRunResult) => void = () => {};
  const scripts = binaryScripts();
  scripts[`cctop query summary --session ${SESSION} --surface pane`] = () => new Promise<ProcessRunResult>((resolve) => (answer = resolve));
  const { poller, model } = bootPoller(scripts);
  poller.start();
  await settle();
  // The pane closes while the summary is still running; it answers afterwards.
  poller.stop();
  answer(ok(JSON.stringify(fixture('summary'))));
  await settle();
  await settle();
  assert.equal(model().query.summary, undefined, 'the answer predates the stop');
});

test('an older answer landing after a newer one of the same verb is dropped', async () => {
  let answer: (r: ProcessRunResult) => void = () => {};
  let calls = 0;
  const scripts = binaryScripts();
  scripts[`cctop query summary --session ${SESSION} --surface pane`] = () => {
    calls += 1;
    if (calls === 1) return new Promise<ProcessRunResult>((resolve) => (answer = resolve));
    return Promise.resolve(ok(JSON.stringify({ which: 'newer' })));
  };
  const { poller, model } = bootPoller(scripts);
  poller.start();
  await settle();
  await poller.queryNow('summary');
  assert.deepEqual(model().query.summary, { which: 'newer' });
  answer(ok(JSON.stringify({ which: 'older' })));
  for (let i = 0; i < 5; i++) await settle();
  assert.deepEqual(model().query.summary, { which: 'newer' }, 'the round\'s older answer does not overwrite it');
});

test('a round running when the pane closes asks nothing more and applies nothing after the stop', async () => {
  let answer: (r: ProcessRunResult) => void = () => {};
  const scripts = binaryScripts();
  scripts[`cctop query summary --session ${SESSION} --surface pane`] = () => new Promise<ProcessRunResult>((resolve) => (answer = resolve));
  const { $, poller, model } = bootPoller(scripts);
  poller.start();
  await settle();
  const asked = queries($).length;
  const ticks = model().queryAt;
  poller.stop();
  answer(ok(JSON.stringify(fixture('summary'))));
  for (let i = 0; i < 5; i++) await settle();
  assert.equal(queries($).length, asked, 'no verb after the summary is queried');
  assert.deepEqual(model().query, {}, 'nothing applied');
  assert.equal(model().queryAt, ticks, 'no tick');
});

test('/clear between turns: the open pane follows the new id at the next turn, with no session.start', async () => {
  const { $, start, open, turnStart, turnComplete, render } = bootHooks(binaryScripts());
  await start();
  await settle();
  await open();
  await settle();
  await turnStart();
  await turnComplete();
  await settle();
  assert.equal(readMarker($, MARKER)?.open, true);
  const before = queries($).length;

  // `/clear`: a new id, a fresh context, and the binary forgets the old id.
  $.session.scripted.id = NEXT;
  $.session.scripted.usage = { startedAt: 0, context: { tokens: 12_000, window: 200_000 }, rateLimits: [] };
  Object.assign($.process.script, rotatedScripts());
  await turnStart();
  await settle();
  await settle();
  assert.equal(readMarker($, MARKER)?.open, false, 'the old id’s marker closed');
  const next = readMarker($, NEXT_MARKER);
  assert.equal(next?.open, true, 'the new id’s marker open');
  assert.equal(next?.loaded, true);
  const after = queries($).slice(before);
  // A turn runs: the busy tick skips the idle-only verbs (advice).
  assert.ok(after.length >= POLLED.length - 1, 'the new session is queried at once, not at the next timer');
  assert.ok(after.every((argv) => argv[4] === NEXT), JSON.stringify(after));
  assert.ok(!$.ui.logs.some((l) => l.includes('no session matches')), JSON.stringify($.ui.logs));
  const rows = await render(80, 'inline');
  assert.ok(rows.some((r) => r.includes('context 12k / 200k (6 %)')), `the new session’s context, read at once: ${JSON.stringify(rows)}`);
  assert.ok(rows.some((r) => /turn 1\b/.test(r)), `the running turn is the new session’s first: ${JSON.stringify(rows)}`);
  assert.ok(!rows.some((r) => r.includes('stale')));
});

test('/clear in an idle session: the timer sees it, and the context is read again without a turn', async () => {
  const { $, start, open, turnStart, turnComplete, render } = bootHooks(binaryScripts());
  await start();
  await settle();
  await open();
  await settle();
  await turnStart();
  await turnComplete();
  await settle();
  $.session.scripted.id = NEXT;
  $.session.scripted.usage = { startedAt: 0, context: { tokens: 12_000, window: 200_000 }, rateLimits: [] };
  Object.assign($.process.script, rotatedScripts());
  $.clock.tick(10_000);
  for (let i = 0; i < 4; i++) await settle();
  assert.equal(readMarker($, NEXT_MARKER)?.open, true);
  const rows = await render(80, 'inline');
  assert.ok(rows.some((r) => r.includes('context 12k / 200k (6 %)')), JSON.stringify(rows));
});

test('/clear while the pane is closed: the markers follow the id and nothing is polled', async () => {
  const { $, start, turnStart } = bootHooks(binaryScripts());
  await start();
  await settle();
  assert.equal(readMarker($, MARKER)?.loaded, true);
  $.session.scripted.id = NEXT;
  Object.assign($.process.script, rotatedScripts());
  await turnStart();
  await settle();
  assert.equal(readMarker($, MARKER)?.open, false);
  const next = readMarker($, NEXT_MARKER);
  assert.equal(next?.loaded, true, 'cctop pane status finds the module under the new id');
  assert.equal(next?.open, false);
  // The limits the model dropped with the old id are read again at once, not at the next turn.complete.
  assert.deepEqual((next?.facts as { agentLimits?: unknown } | undefined)?.agentLimits, { concurrent: 20, depth: 3, isBackgroundEnabled: true });
  assert.equal(next?.sessionId, NEXT);
  assert.equal(queries($).length, 0, 'closed: nothing polled');
});

test('a pane opened before detection ends starts polling once the binary is found', async () => {
  let answer: (r: ProcessRunResult) => void = () => {};
  const scripts = binaryScripts();
  scripts['cctop --version'] = () => new Promise<ProcessRunResult>((resolve) => (answer = resolve));
  const { $, start, open } = bootHooks(scripts);
  await start();
  await open();
  await settle();
  assert.equal(queries($).length, 0);
  answer(ok('cctop 0.9.0\n'));
  await settle();
  assert.equal(queries($, 'summary').length, 1);
});

// `$.session.info()` (PRD 6 US-001): the transcript path says exactly which
// transcript to read; without one the id is looked up as before.
const PATH_A = '/home/user/.claude/projects/-home-user-project/fake-session.jsonl';
const PATH_B = '/home/user/.claude/projects/-home-user-project/next-session.jsonl';

function pathScripts(path: string): Record<string, ProcessScript> {
  const scripts = binaryScripts();
  for (const verb of QUERY_FIXTURES) {
    delete scripts[`cctop query ${verb} --session ${SESSION} --surface pane`];
    scripts[`cctop query ${verb} --session ${path} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  }
  return scripts;
}

test('session.info: queries carry the transcript path when known and the id otherwise', async () => {
  const { $, start, open } = bootHooks({ ...binaryScripts(), ...pathScripts(PATH_A) });
  $.session.scripted.info = { transcriptPath: '' };
  await start();
  await settle();
  await open();
  await settle();
  assert.ok(queries($).length > 0);
  assert.ok(queries($).every((argv) => argv[4] === SESSION), 'a session that keeps no transcript is queried by id');

  const second = bootHooks(pathScripts(PATH_A));
  second.$.session.scripted.info = { transcriptPath: PATH_A, platform: 'macos' };
  await second.start();
  await settle();
  await second.open();
  await settle();
  assert.ok(queries(second.$).length > 0);
  assert.ok(queries(second.$).every((argv) => argv[4] === PATH_A), JSON.stringify(queries(second.$)[0]));
  assert.equal(second.$.ui.logs.filter((l) => l.includes('failed')).length, 0, JSON.stringify(second.$.ui.logs));
});

test('session.info: a rotated id switches to the new transcript path, never the old one', async () => {
  const scripts = pathScripts(PATH_A);
  for (const verb of QUERY_FIXTURES) {
    scripts[`cctop query ${verb} --session ${PATH_B} --surface pane`] = ok(JSON.stringify(fixture(verb)));
  }
  const { $, start, open, turnStart } = bootHooks(scripts);
  $.session.scripted.info = { transcriptPath: PATH_A };
  await start();
  await settle();
  await open();
  await settle();
  const before = queries($).length;
  $.session.scripted.id = NEXT;
  $.session.scripted.info = { transcriptPath: PATH_B };
  await turnStart();
  await settle();
  const after = queries($).slice(before);
  assert.ok(after.length > 0, 'the new session was queried at once');
  assert.ok(after.every((argv) => argv[4] === PATH_B), JSON.stringify(after.map((a) => a[4])));
  assert.equal(readMarker($, NEXT_MARKER)?.sessionId, NEXT);
});

test('session.info: the marker carries facts (rules, platform, screen reader) and follows a change', async () => {
  const { $, start, turnStart } = bootHooks(binaryScripts());
  $.session.scripted.info = { transcriptPath: '', platform: 'macos', isScreenReader: true, dataRules: ['zdr', 'acme'] };
  await start();
  await settle();
  const facts = readMarker($, MARKER)?.facts;
  assert.deepEqual(facts, { dataRules: ['zdr', 'acme'], platform: 'macos', isScreenReader: true, agentLimits: { concurrent: 20, depth: 3, isBackgroundEnabled: true } });
  // The rules can change mid-session: the next turn writes them.
  $.session.scripted.info = { transcriptPath: '', platform: 'macos', dataRules: [] };
  await turnStart();
  await settle();
  assert.deepEqual(readMarker($, MARKER)?.facts, { dataRules: [], platform: 'macos', agentLimits: { concurrent: 20, depth: 3, isBackgroundEnabled: true } });
  // A failing read keeps what was known and logs once per failure.
  $.session.info = () => Promise.reject(new Error('gone'));
  await turnStart();
  await settle();
  assert.deepEqual(readMarker($, MARKER)?.facts, { dataRules: [], platform: 'macos', agentLimits: { concurrent: 20, depth: 3, isBackgroundEnabled: true } });
  assert.ok($.ui.logs.some((l) => l.includes('session.info failed: Error: gone')));
});

// `$.agent.limits()` (PRD 6 US-002): read at session.start and at each
// turn.complete, written to the marker; a failing read keeps what was known.
test('agent.limits: read at session.start and turn.complete, written to the marker', async () => {
  const { $, start, turnStart, turnComplete } = bootHooks(binaryScripts());
  $.agent.scripted.concurrent = 10;
  $.agent.scripted.depth = 2;
  await start();
  await settle();
  assert.deepEqual(readMarker($, MARKER)?.facts, { agentLimits: { concurrent: 10, depth: 2, isBackgroundEnabled: true } });
  // Not on turn.start; read again on turn.complete.
  $.agent.scripted.isBackgroundEnabled = false;
  await turnStart();
  await settle();
  assert.equal((readMarker($, MARKER)?.facts as { agentLimits: { isBackgroundEnabled: boolean } }).agentLimits.isBackgroundEnabled, true);
  await turnComplete();
  await settle();
  assert.deepEqual(readMarker($, MARKER)?.facts, { agentLimits: { concurrent: 10, depth: 2, isBackgroundEnabled: false } });
  // A failing read keeps what was known and logs.
  $.agent.limits = () => Promise.reject(new Error('gone'));
  await turnComplete();
  await settle();
  assert.deepEqual(readMarker($, MARKER)?.facts, { agentLimits: { concurrent: 10, depth: 2, isBackgroundEnabled: false } });
  assert.ok($.ui.logs.some((l) => l.includes('agent.limits failed: Error: gone')));
});

test('session.info: no facts in the marker before the first read', async () => {
  const { $, poller } = bootPoller();
  await poller.tick();
  assert.equal(readMarker($, MARKER)?.facts, undefined);
});

// Screen reader mode (PRD 6 US-001): where the view bar draws a glyph-only
// badge, a word replaces it. The bar has none today (tabs and the
// `bin · shim · hooks` badges are words), so nothing is swapped and the bar
// reads the same with the mode on: no token of it is a bare symbol.
test('session.info: under isScreenReader the view bar holds no glyph-only token', async () => {
  const { $, start, open, render } = bootHooks(binaryScripts());
  $.session.scripted.info = { transcriptPath: '', isScreenReader: true, dataRules: ['hipaa'] };
  await start();
  await settle();
  await open();
  await settle();
  const rows = await render(120);
  const bar = rows.findIndex((r) => r.startsWith('cctop'));
  assert.ok(bar >= 0, JSON.stringify(rows.slice(0, 6)));
  const tokens = rows[bar].split(/\s+/).filter((t) => t !== '');
  assert.ok(tokens.length > 3);
  assert.ok(tokens.every((t) => /[\p{L}\p{N}]/u.test(t)), JSON.stringify(tokens));
});

test('pollNow runs a round at once; during one in flight it runs exactly one follow-up', async () => {
  const scripts = binaryScripts();
  const key = `cctop query summary --session ${SESSION} --surface pane`;
  const answer = scripts[key] as ProcessRunResult;
  let release: () => void = () => undefined;
  let calls = 0;
  // The first summary is held open; later ones answer at once.
  scripts[key] = () => {
    calls += 1;
    return calls === 1 ? new Promise<ProcessRunResult>((resolve) => (release = () => resolve(answer))) : Promise.resolve(answer);
  };
  const { $, poller, busy } = bootPoller(scripts);
  await busy();
  poller.start();
  await settle();
  assert.equal(queries($, 'summary').length, 1, 'the first round is in flight');
  poller.pollNow();
  poller.pollNow();
  await settle();
  assert.equal(queries($, 'summary').length, 1, 'nothing starts beside a round in flight');
  release();
  for (let i = 0; i < 10; i += 1) await settle();
  assert.equal(queries($, 'summary').length, 2, 'two pollNow calls leave exactly one follow-up round');
  poller.pollNow();
  for (let i = 0; i < 10; i += 1) await settle();
  assert.equal(queries($, 'summary').length, 3, 'with nothing in flight it polls once now');
});

test('pollNow on a stopped poller does nothing', async () => {
  const { $, poller } = bootPoller();
  poller.pollNow();
  await settle();
  assert.equal(queries($).length, 0);
});

// Issue #73: an answer whose text did not change is not applied again, so
// it builds no new model object and asks for no render.
test('a round whose answers did not change dispatches nothing that draws', async () => {
  const { poller, model } = bootPoller(roundScripts());
  await poller.tick();
  const before = model();
  await poller.tick();
  assert.equal(model().query, before.query, 'the same answers object');
  assert.equal(needsRender(before, model()), false);
});

test('a round with one changed verb applies only that verb', async () => {
  const { $, poller, model } = bootPoller(roundScripts());
  await poller.tick();
  const before = model();
  const tools = { ...fixture<Record<string, unknown>>('tools'), changed: true };
  const answers = Object.fromEntries(POLLED.map((v) => [v, v === 'tools' ? tools : fixture(v)]));
  $.process.script[roundKey(POLLED)] = ok(JSON.stringify({ schema: 1, answers, errors: {} }));
  await poller.tick();
  assert.deepEqual(model().query.tools, tools);
  assert.equal(model().query.summary, before.query.summary, 'an unchanged verb keeps its object');
  assert.equal(model().query.events, before.query.events);
});

// The skip trusts the poller's own last text only while the model still
// holds what the poller applied: an answer the pane applied itself (a
// snooze's coach answer) is replaced by the next poll even when the poll's
// text is the same as the poller's last.
test('an answer applied outside the poller is replaced by the next poll, round or single verb', async () => {
  for (const scripts of [roundScripts(), binaryScripts(HELP)]) {
    const { poller, model, set } = bootPoller(scripts);
    await poller.tick();
    set(reduce(model(), { type: 'query', verb: 'coach', data: { snooze: 'A36 snoozed for 5 turns' } }));
    await poller.tick();
    assert.deepEqual(model().query.coach, fixture('coach'));
  }
});

test('a single-verb poll (no round) skips an unchanged stdout', async () => {
  const { poller, model } = bootPoller(binaryScripts(HELP));
  await poller.tick();
  const before = model();
  await poller.tick();
  assert.equal(model().query.summary, before.query.summary);
  assert.equal(model().query, before.query);
  assert.equal(needsRender(before, model()), false);
});

test('after a /clear the first answers apply even when their text is the same', async () => {
  const { $, poller, model } = bootPoller(binaryScripts(HELP));
  await poller.tick();
  $.session.scripted.id = NEXT;
  Object.assign($.process.script, rotatedScripts());
  await poller.sync();
  assert.deepEqual(model().query, {});
  await poller.tick();
  assert.deepEqual(model().query.summary, fixture('summary'));
});

test('a verb that failed and answers the same text again clears its error', async () => {
  const { $, poller, model } = bootPoller(roundScripts());
  await poller.tick();
  const tools = model().query.tools;
  $.process.script[roundKey(POLLED)] = roundAnswer(POLLED, { tools: 'panicked' });
  await poller.tick();
  assert.deepEqual(model().queryErrors, { tools: 'panicked' });
  $.process.script[roundKey(POLLED)] = roundAnswer(POLLED);
  await poller.tick();
  assert.equal(model().queryErrors.tools, undefined);
  assert.equal(model().query.tools, tools, 'the old answer, the same object');
});

test('the first answers after a restart are applied again, even unchanged: they are the open\'s baseline', async () => {
  const { poller, model } = bootPoller(roundScripts());
  await poller.tick();
  const before = model().query.coach;
  poller.stop();
  poller.start();
  await settle();
  await settle();
  assert.notEqual(model().query.coach, before, 'a new object, so the open takes it as its baseline');
  assert.deepEqual(model().query.coach, before);
  poller.stop();
});

// Issue #73: a round that took long waits longer before the next, so the
// binary takes at most about a quarter of the wall clock.
test('pollInterval: a slow round stretches the interval, capped at a minute', () => {
  const idleModel = reduce(initialModel(), { type: 'binary', binary: 'present' });
  const busyModel = reduce(idleModel, { type: 'turn.start', at: T0 });
  assert.equal(pollInterval(busyModel), 2000);
  assert.equal(pollInterval(busyModel, 0), 2000);
  assert.equal(pollInterval(busyModel, 3000), 12000);
  assert.equal(pollInterval(idleModel, 2000), 10000);
  assert.equal(pollInterval(idleModel, 20000), 60000);
  assert.equal(pollInterval(idleModel, null), 10000);
  assert.equal(staleAfter(2000), 30000);
  assert.equal(staleAfter(60000), 180000);
});

test('a round that took 3 s while busy: the next tick is 12 s later, a fast one brings 2 s back', async () => {
  const busyVerbs = POLLED.filter((v) => v !== 'advice');
  const { $, poller, busy, advance } = bootPoller(roundScripts());
  // A slow round answers when the test says so; a fast one at once.
  let slow = true;
  let release: () => void = () => {};
  $.process.script[roundKey(busyVerbs)] = () =>
    slow ? new Promise<ProcessRunResult>((resolve) => (release = () => resolve(roundAnswer(busyVerbs)))) : Promise.resolve(roundAnswer(busyVerbs));
  await busy();
  poller.start();
  await settle();
  const rounds = () => queries($).filter((argv) => argv[2] === 'round').length;
  await advance(3000);
  release();
  await settle();
  await settle();
  assert.equal(rounds(), 1, 'one round in 3 s: the 2 s tick found it running');
  await advance(11_000);
  assert.equal(rounds(), 1, 'nothing for 12 s after a 3 s round');
  await advance(1000);
  assert.equal(rounds(), 2);
  // This one is fast: the busy 2 s are back.
  slow = false;
  release();
  await settle();
  await settle();
  await advance(2000);
  assert.equal(rounds(), 3);
  await advance(2000);
  assert.equal(rounds(), 4);
  poller.stop();
});

test('stale waits three intervals once the interval is stretched', async () => {
  const scripts = roundScripts();
  scripts[roundKey(POLLED)] = () => new Promise<ProcessRunResult>(() => {});
  const from: Model = { ...reduce(initialModel(), { type: 'binary', binary: 'present' }), lastRoundMs: 15_000 };
  const { poller, model, advance } = bootPoller(scripts, from);
  poller.start();
  await settle();
  await advance(45_000, 5000);
  assert.equal(model().stale, false, 'not after 30 s: the interval is a minute');
  await advance(135_000, 5000);
  assert.equal(model().stale, false, 'exactly three intervals is not older');
  await advance(60_000, 5000);
  assert.equal(model().stale, true);
  poller.stop();
});

// ---- The engine (#76): one `cctop serve` per open pane instead of polling.

// The poller over the fake's held children: `cctop serve` instead of polling.
function bootEngine(process: Record<string, ProcessScript> = roundScripts(), children: (argv: string[]) => 'accept' | Error = () => 'accept') {
  const $ = fakeEngine({ now: T0, process, env: { HOME: '/home/user' }, children });
  let off = false;
  // Where each log line went: the transcript (the default) or the debug log.
  const sinks: string[] = [];
  const engine: PollerEngine = {
    ...$,
    ui: {
      log: (text, options) => {
        $.ui.log(text);
        sinks.push(`${options?.to ?? 'transcript'}: ${text}`);
      },
    },
    home: () => $.env.get('HOME'),
    child: $.process as unknown as Children,
    engineOff: () => off,
  };
  let model: Model = reduce(initialModel(), { type: 'binary', binary: 'present' });
  let queryChanges = 0;
  const poller = createPoller(
    engine,
    () => model,
    (next) => {
      if (next.query !== model.query) queryChanges += 1;
      model = next;
    },
  );
  const advance = async (ms: number, step = 1000) => {
    for (let left = ms; left > 0; left -= step) {
      $.clock.tick(Math.min(step, left));
      await settle();
    }
  };
  const child = (i = 0) => {
    const c = $.children?.opened[i];
    assert.ok(c, `child ${i}`);
    return c;
  };
  return {
    $,
    poller,
    model: () => model,
    set: (next: Model) => {
      model = next;
    },
    advance,
    child,
    queryChanges: () => queryChanges,
    sinks,
    setOff: (v: boolean) => {
      off = v;
    },
  };
}

const ENGINE_HELLO = `${JSON.stringify({ kind: 'hello', schema: 1, version: '0.12.0', verbs: [...QUERY_VERBS, 'ledger'] })}\n`;

// An engine round of the fixtures; `answers` only those given (the changed ones).
function engineRound(seq: number, answered: readonly QueryVerb[] = POLLED, changed: readonly QueryVerb[] = answered, errors: Record<string, string> = {}): string {
  const answers = Object.fromEntries(changed.map((v) => [v, fixture(v as (typeof QUERY_FIXTURES)[number])]));
  return `${JSON.stringify({ kind: 'round', seq, ms: 40, answers, errors, answered })}\n`;
}

test('with the engine no cctop query process starts', async () => {
  const { $, poller, model, child, advance } = bootEngine();
  poller.start();
  await settle();
  assert.deepEqual(child().argv, serveArgv(SESSION));
  assert.deepEqual(model().feed, { kind: 'engine' });
  const want = (verbs: QueryVerb[]): string => wantText({ verbs, maxTurns: null, busy: false, shown: true, columns: null, cell: null, frames: 0, palette: 'dark', body: null });
  // What an older engine may lack is wanted once the hello lists it.
  assert.deepEqual(child().sent, [want(POLLED.filter((v) => !OPTIONAL_VERBS.includes(v)))]);
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  assert.equal(child().sent.filter((t) => t.startsWith('{"want"')).at(-1), want(POLLED));
  assert.deepEqual(model().verbs, [...QUERY_VERBS], 'the verbs come from the hello');
  assert.deepEqual(model().query.summary, fixture('summary'));
  assert.equal(model().queryAt, T0);
  await advance(120_000);
  assert.deepEqual(queries($), [], 'no cctop query process');
  assert.deepEqual(child().sent.filter((t) => t.startsWith('{"poll"')), [], 'the timer asks the engine nothing: it computes on its own');
  assert.equal($.process.calls.length, 0, 'not even --help');
  assert.equal($.children?.opened.length, 1);
});

test('an engine round builds the same model as a polled round', async () => {
  const polled = bootPoller(roundScripts({ coach: 'boom' }));
  await polled.poller.tick();
  const engine = bootEngine();
  engine.poller.start();
  await settle();
  engine.child().out(ENGINE_HELLO + engineRound(1, POLLED.filter((v) => v !== 'coach'), undefined, { coach: 'boom' }));
  await settle();
  assert.deepEqual(engine.model().query, polled.model().query);
  assert.deepEqual(engine.model().queryErrors, polled.model().queryErrors);
  assert.equal(engine.model().queryErrors.coach, 'boom');
});

test('an unchanged engine round causes no dispatch beyond the tick', async () => {
  const { poller, child, queryChanges, model } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  const before = queryChanges();
  const held = model().query;
  // The engine sends only what changed: here nothing, every verb answered.
  child().out(engineRound(2, POLLED, []));
  await settle();
  // The same answers once more in full: the text is the same, nothing applied.
  child().out(engineRound(3));
  await settle();
  assert.equal(queryChanges(), before);
  assert.equal(model().query, held);
});

test('the engine going down falls back to polling at once', async () => {
  const { $, poller, child, model, sinks } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  child().exit(1);
  await settle();
  await settle();
  assert.deepEqual(queries($), [roundKey(POLLED).split(' ')], 'one polled round, at once');
  assert.deepEqual(model().feed, { kind: 'poll', why: 'exited' });
  assert.equal($.ui.logs.filter((l) => l.includes('engine unavailable (exited')).length, 1, $.ui.logs.join('\n'));
  assert.deepEqual(sinks.filter((l) => l.includes('engine unavailable')).map((l) => l.split(':')[0]), ['debug'], 'not in the transcript');
  // The next round is polled again at the cadence, and no second engine starts within this open.
  $.clock.tick(10_000);
  await settle();
  assert.equal(queries($).length, 2);
  assert.equal($.children?.opened.length, 1);
});

test('paused sends shown false and no poll; a hidden turn end polls coach and summary; resume sends shown true, which the engine answers: no second poll', async () => {
  const { poller, child } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  child().sent.length = 0;
  poller.pause();
  await settle();
  poller.pollNow();
  await poller.tick(HIDDEN_VERBS);
  await settle();
  poller.resume();
  await settle();
  assert.deepEqual(child().sent, [
    wantText({ verbs: POLLED, maxTurns: null, busy: false, shown: false, columns: null, cell: null, frames: 0, palette: 'dark', body: null }),
    pollText(HIDDEN_VERBS, false),
    wantText({ verbs: POLLED, maxTurns: null, busy: false, shown: true, columns: null, cell: null, frames: 0, palette: 'dark', body: null }),
  ]);
});

// Fresh review of #76: a /resume or /branch picked while the pane was hidden
// (the picker covers it) is followed when the pane is shown again, not one
// timer interval later.
test('a session changed while hidden is followed as the pane is shown again', async () => {
  const { $, poller, child } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  poller.pause();
  await settle();
  $.session.scripted.id = NEXT;
  poller.resume();
  await settle();
  await settle();
  assert.equal(child(0).closed, true);
  assert.deepEqual(child(1).argv, serveArgv(NEXT));
});

test('queryNow sends a want with the new maxTurns and resolves on the next round', async () => {
  const { poller, child, model, set } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  set(reduce(model(), { type: 'render', at: T0, placement: 'dock', bodyColumns: 72, viewportColumns: 160 }));
  let done = false;
  const asked = poller.queryNow('overview').then(() => (done = true));
  await settle();
  assert.equal(child().sent.at(-1), wantText({ verbs: POLLED, maxTurns: maxTurnsFor(72), busy: false, shown: true, columns: null, cell: null, frames: 0, palette: 'dark', body: null }));
  assert.equal(done, false);
  child().out(engineRound(2, POLLED, []));
  await asked;
  assert.equal(done, true);
});

test('a rotated session id replaces the engine', async () => {
  const { $, poller, child } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  $.session.scripted.id = NEXT;
  assert.equal(await poller.sync(), true);
  await settle();
  assert.equal(child(0).closed, true);
  assert.deepEqual(child(1).argv, serveArgv(NEXT));
  assert.match(child(1).sent[0] ?? '', /^\{"want":/);
});

test('stale: no engine line for 30 s turns stale; a beat clears it', async () => {
  const { poller, child, model, advance } = bootEngine();
  poller.start();
  await settle();
  child().out(ENGINE_HELLO + engineRound(1));
  await settle();
  await advance(40_000);
  assert.equal(model().stale, true);
  child().out(`${JSON.stringify({ kind: 'round', seq: 9, ms: 0, answers: {}, errors: {}, answered: [] })}\n`);
  await settle();
  await settle();
  assert.equal(model().stale, false);
});

test('the engine is not tried while CCTOP_PANE_ENGINE is off, nor where Claude Code has no process.open', async () => {
  const off = bootEngine();
  off.setOff(true);
  off.poller.start();
  await settle();
  assert.equal(off.$.children?.opened.length, 0);
  assert.deepEqual(off.model().feed, { kind: 'poll', why: 'off' });
  assert.deepEqual(queries(off.$), [roundKey(POLLED).split(' ')]);
  // No `open` on $.process (2.1.332): polled, and nothing logged for it.
  const old = bootPoller(roundScripts());
  old.poller.start();
  await settle();
  assert.deepEqual(old.model().feed, { kind: 'poll', why: 'no process.open' });
  assert.deepEqual(queries(old.$), [roundKey(POLLED).split(' ')]);
  assert.deepEqual(old.$.ui.logs.filter((l) => l.includes('engine')), []);
});
