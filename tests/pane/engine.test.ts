// The pane's side of `cctop serve` (#76): the line splitter, the message
// parser, what the pane sends, and the link that holds one child open.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { QUERY_VERBS, type QueryVerb } from '../../plugin/hooks/model';
import { createEngineLink, createLines, LEASE_TEXT, parseEngineLine, pollText, serveArgv, wantText, type Children, type EngineMessage } from '../../plugin/hooks/engine';
import { fakeEngine } from './harness';

test('a piece that ends mid-line waits for the rest', () => {
  const lines = createLines();
  assert.deepEqual(lines.push('{"kind":"he'), []);
  assert.deepEqual(lines.push('llo"}\n{"a'), ['{"kind":"hello"}']);
  assert.deepEqual(lines.push('":1}\n'), ['{"a":1}']);
});

test('two lines in one piece, and an empty line, come out apart', () => {
  const lines = createLines();
  assert.deepEqual(lines.push('a\n\nb\n'), ['a', 'b']);
  assert.deepEqual(lines.push('c'), []);
  assert.deepEqual(lines.push('\n'), ['c']);
});

test('a long line in many pieces is joined once', () => {
  const lines = createLines();
  const join = Array.prototype.join;
  let joins = 0;
  Array.prototype.join = function (this: unknown[], sep?: string) {
    joins += 1;
    return join.call(this, sep);
  };
  try {
    for (let i = 0; i < 50_000; i++) assert.deepEqual(lines.push('abcd'), []);
    const out = lines.push('\n');
    assert.equal(out.length, 1);
    assert.equal(out[0]?.length, 200_000);
  } finally {
    Array.prototype.join = join;
  }
  assert.ok(joins <= 2, `${joins} joins`);
});

test('the parser keeps the known kinds and verbs', () => {
  assert.deepEqual(parseEngineLine('{"kind":"hello","schema":1,"version":"0.12.0","verbs":["summary","coach","later"]}'), {
    kind: 'hello',
    version: '0.12.0',
    verbs: ['summary', 'coach', 'later'],
    draws: [],
    palettes: [],
  });
  assert.deepEqual(parseEngineLine('{"kind":"round","seq":3,"ms":12,"answers":{"summary":{"a":1},"nope":{}},"errors":{"coach":"x","nope":"y"},"answered":["summary","nope"]}'), {
    kind: 'round',
    seq: 3,
    ms: 12,
    answers: { summary: { a: 1 } },
    errors: { coach: 'x' },
    answered: ['summary'],
  });
  assert.deepEqual(parseEngineLine('{"kind":"failed","seq":1,"ms":2,"error":"no session matches"}'), {
    kind: 'failed',
    seq: 1,
    ms: 2,
    error: 'no session matches',
  });
  for (const bad of ['{"kind":"other"}', '[]', '"x"', '{"kind":"round","seq":1', '{"kind":"round","seq":1,"ms":1,"answered":[]}', 'null']) {
    assert.equal(parseEngineLine(bad), null, bad);
  }
});

test('what the pane sends is verbs, numbers and booleans only', () => {
  let seed = 7;
  const random = (): number => {
    seed = (seed * 16807) % 2147483647;
    return seed / 2147483647;
  };
  const want = /^\{"want":\{"verbs":\[("[a-z-]+"(,"[a-z-]+")*)?\],"maxTurns":(null|\d+),"busy":(true|false),"shown":(true|false),"columns":(null|\d+),"cell":(null|\{"w":\d+,"h":\d+\}),"frames":\d,"palette":"(dark|light)","body":(null|"(context|cache|cost|tools)")\}\}\n$/;
  const poll = /^\{"poll":\{"verbs":(null|\[("[a-z-]+"(,"[a-z-]+")*)?\]),"fresh":(true|false)\}\}\n$/;
  for (let i = 0; i < 200; i++) {
    const verbs: QueryVerb[] = QUERY_VERBS.filter(() => random() < 0.5);
    const maxTurns = random() < 0.2 ? null : 1 + Math.floor(random() * 200);
    const columns = random() < 0.5 ? null : 1 + Math.floor(random() * 300);
    const cell = random() < 0.5 ? null : { w: 12 + Math.floor(random() * 5), h: 32 };
    const text = wantText({ verbs, maxTurns, busy: random() < 0.5, shown: random() < 0.5, columns, cell, frames: 0, palette: random() < 0.5 ? 'dark' : 'light', body: random() < 0.5 ? null : 'cache' });
    assert.match(text, want);
    assert.match(pollText(random() < 0.3 ? null : verbs, random() < 0.5), poll);
  }
  assert.equal(LEASE_TEXT, '{"lease":true}\n');
  assert.deepEqual(serveArgv('/p/s.jsonl'), ['cctop', 'serve', '--session', '/p/s.jsonl', '--surface', 'pane']);
});

// The link over the fake's held children, with the fake's manual clock.
const settle = () => new Promise<void>((resolve) => setTimeout(resolve, 0));
const HELLO = '{"kind":"hello","schema":1,"version":"0.12.0","verbs":["summary"]}\n';

function bootLink() {
  const $ = fakeEngine({ children: () => 'accept' });
  const messages: EngineMessage[] = [];
  const downs: [string, string][] = [];
  const link = createEngineLink($.process as unknown as Children, $.clock, (text) => $.ui.log(text), {
    message: (m) => messages.push(m),
    down: (why, detail) => downs.push([why, detail]),
  });
  const child = (i = 0) => {
    const c = $.children?.opened[i];
    assert.ok(c, `child ${i}`);
    return c;
  };
  return { $, link, messages, downs, child };
}

test('the link opens cctop serve with the key and hears its lines', async () => {
  const { link, messages, downs, child } = bootLink();
  assert.equal(link.state(), 'off');
  link.start('/p/s.jsonl');
  assert.equal(link.state(), 'starting');
  assert.equal(link.key(), '/p/s.jsonl');
  await settle();
  assert.deepEqual(child().argv, serveArgv('/p/s.jsonl'));
  child().out(HELLO.slice(0, 20));
  await settle();
  assert.equal(messages.length, 0, 'half a line waits');
  child().out(HELLO.slice(20));
  await settle();
  assert.deepEqual(messages, [{ kind: 'hello', version: '0.12.0', verbs: ['summary'], draws: [], palettes: [] }]);
  assert.equal(link.state(), 'serving');
  assert.deepEqual(downs, []);
});

test('an exit before hello is no serve, after hello exited', async () => {
  const first = bootLink();
  first.link.start('k');
  await settle();
  first.child().err("error: unrecognized subcommand 'serve'\n");
  first.child().exit(2);
  await settle();
  assert.equal(first.downs.length, 1);
  assert.equal(first.downs[0]?.[0], 'no serve');
  assert.match(first.downs[0]?.[1] ?? '', /exit 2: error: unrecognized subcommand/);
  assert.equal(first.link.state(), 'off');
  const second = bootLink();
  second.link.start('k');
  await settle();
  second.child().out(HELLO);
  second.child().exit(0);
  await settle();
  assert.deepEqual(second.downs.map(([why]) => why), ['exited']);
  // A rejected open counts as no serve too.
  const $ = fakeEngine({ children: () => new Error('spawn ENOENT') });
  const downs: string[] = [];
  const link = createEngineLink($.process as unknown as Children, $.clock, () => {}, { message: () => {}, down: (why, detail) => downs.push(`${why}: ${detail}`) });
  link.start('k');
  await settle();
  assert.equal(downs.length, 1);
  assert.match(downs[0] ?? '', /^no serve: .*ENOENT/);
});

test('no hello in ten seconds is no hello, and the child is closed', async () => {
  const { $, link, downs, child } = bootLink();
  link.start('k');
  await settle();
  $.clock.tick(9_999);
  await settle();
  assert.deepEqual(downs, []);
  $.clock.tick(1);
  await settle();
  assert.deepEqual(downs.map(([why]) => why), ['no hello']);
  assert.equal(child().closed, true);
  assert.equal($.clock.pending(), 0);
});

test('a piece of a stopped link is dropped', async () => {
  const { $, link, messages, downs, child } = bootLink();
  link.start('k');
  await settle();
  await link.stop();
  assert.equal(child().closed, true, 'closing the pane stops the engine');
  assert.equal(link.state(), 'off');
  child().out(HELLO);
  child().exit(0);
  await settle();
  assert.deepEqual(messages, []);
  assert.deepEqual(downs, [], 'a stop is no failure');
  assert.equal($.clock.pending(), 0, 'the hello timer is gone');
  // A stop before the open answered closes the child it opens.
  link.start('k2');
  void link.stop();
  await settle();
  assert.equal(child(1).closed, true);
});

test('sends go out in order and one failure is logged once', async () => {
  const { $, link, child } = bootLink();
  link.start('k');
  // Sent before the open answered: they wait for it.
  link.send('a\n');
  link.send('b\n');
  await settle();
  link.send('c\n');
  await settle();
  assert.deepEqual(child().sent, ['a\n', 'b\n', 'c\n']);
  // A pipe that refuses: each send fails, the log says so once.
  ($.process as unknown as { send: Children['send'] }).send = () => Promise.reject(new Error('EPIPE'));
  link.send('x\n');
  link.send('y\n');
  await settle();
  assert.equal($.ui.logs.filter((l) => l.includes('engine send failed')).length, 1, $.ui.logs.join('\n'));
  // Fresh review of #76 (nit): once per engine, not once per module: the
  // next engine's first failure is logged too.
  await link.stop();
  link.start('k2');
  await settle();
  link.send('z\n');
  await settle();
  assert.equal($.ui.logs.filter((l) => l.includes('engine send failed')).length, 2, $.ui.logs.join('\n'));
});

// -- #77: the engine draws the charts --------------------------------------

test('wantText puts columns, cell, frames, the palette and the body after shown', () => {
  const text = wantText({ verbs: ['overview'], maxTurns: 16, busy: false, shown: true, columns: 105, cell: { w: 16, h: 32 }, frames: 0, palette: 'light', body: null });
  assert.equal(text, '{"want":{"verbs":["overview"],"maxTurns":16,"busy":false,"shown":true,"columns":105,"cell":{"w":16,"h":32},"frames":0,"palette":"light","body":null}}\n');
  assert.equal(
    wantText({ verbs: [], maxTurns: null, busy: false, shown: true, columns: null, cell: null, frames: 0, palette: 'dark', body: null }),
    '{"want":{"verbs":[],"maxTurns":null,"busy":false,"shown":true,"columns":null,"cell":null,"frames":0,"palette":"dark","body":null}}\n',
  );
});

test('parseEngineLine reads draws, pictures and drawnFor, and drops a malformed picture', () => {
  const hello = parseEngineLine('{"kind":"hello","schema":1,"version":"0.12.0","verbs":["summary"],"draws":["cells","png"],"palettes":["dark","light"]}');
  assert.deepEqual(hello, { kind: 'hello', version: '0.12.0', verbs: ['summary'], draws: ['cells', 'png'], palettes: ['dark', 'light'] });
  const round = parseEngineLine(
    JSON.stringify({
      kind: 'round',
      seq: 2,
      ms: 5,
      answers: {},
      errors: {},
      answered: ['overview'],
      pictures: {
        'chart-spend': { key: 'chart-spend', cols: 46, rows: 8, cells: 'AAAA' },
        'chart-context': { key: 'chart-context', cols: 98, rows: 8, palette: 'light', png: 'iVBOR', cell: { w: 16, h: 32 }, frames: ['A', 'B'] },
        'chart-cache-bar': null,
        'chart-bad': { key: 'chart-bad', cols: 'wide', rows: 1, cells: 'AAAA' },
        'chart-nothing': { key: 'chart-nothing', cols: 4, rows: 1 },
      },
      drawnFor: { columns: 105, cell: { w: 16, h: 32 }, palette: 'light', body: 'cost' },
    }),
  );
  assert.ok(round !== null && round.kind === 'round');
  assert.deepEqual(round.drawnFor, { columns: 105, cell: { w: 16, h: 32 }, palette: 'light', body: 'cost' });
  assert.deepEqual(Object.keys(round.pictures ?? {}).sort(), ['chart-cache-bar', 'chart-context', 'chart-spend']);
  assert.equal(round.pictures?.['chart-cache-bar'], null);
  assert.deepEqual(round.pictures?.['chart-context'], { key: 'chart-context', cols: 98, rows: 8, palette: 'light', png: 'iVBOR', cell: { w: 16, h: 32 }, frames: ['A', 'B'] });
  assert.equal(round.pictures?.['chart-spend']?.palette, 'dark', 'dark when nothing is said');
  // A round of an engine not asked to draw: no pictures at all.
  const plain = parseEngineLine('{"kind":"round","seq":3,"ms":1,"answers":{},"errors":{},"answered":[]}');
  assert.ok(plain !== null && plain.kind === 'round' && plain.pictures === undefined && plain.drawnFor === undefined);
});

test('a hello without draws is an engine that does not draw', () => {
  const hello = parseEngineLine('{"kind":"hello","schema":1,"version":"0.11.0","verbs":["summary"]}');
  assert.deepEqual(hello, { kind: 'hello', version: '0.11.0', verbs: ['summary'], draws: [], palettes: [] });
});
