// The pane's side of `cctop serve` (#76): the line splitter, the message
// parser, what the pane sends, and the link that holds one child open.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { QUERY_VERBS, type QueryVerb } from '../../plugin/hooks/model';
import { createLines, LEASE_TEXT, parseEngineLine, pollText, serveArgv, wantText } from '../../plugin/hooks/engine';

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
  const want = /^\{"want":\{"verbs":\[("[a-z]+"(,"[a-z]+")*)?\],"maxTurns":(null|\d+),"busy":(true|false),"shown":(true|false)\}\}\n$/;
  const poll = /^\{"poll":\{"verbs":(null|\[("[a-z]+"(,"[a-z]+")*)?\]),"fresh":(true|false)\}\}\n$/;
  for (let i = 0; i < 200; i++) {
    const verbs: QueryVerb[] = QUERY_VERBS.filter(() => random() < 0.5);
    const maxTurns = random() < 0.2 ? null : 1 + Math.floor(random() * 200);
    const text = wantText({ verbs, maxTurns, busy: random() < 0.5, shown: random() < 0.5 });
    assert.match(text, want);
    assert.match(pollText(random() < 0.3 ? null : verbs, random() < 0.5), poll);
  }
  assert.equal(LEASE_TEXT, '{"lease":true}\n');
  assert.deepEqual(serveArgv('/p/s.jsonl'), ['cctop', 'serve', '--session', '/p/s.jsonl', '--surface', 'pane']);
});
