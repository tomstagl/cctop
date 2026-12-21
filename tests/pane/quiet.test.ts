import { test } from 'node:test';
import assert from 'node:assert/strict';
import type { SessionUsage } from 'claude-code';
import { fixture } from './fixture';
import { MODEL_KEYS, initialModel, needsRender, reduce, type Model } from '../../plugin/hooks/model';

// Issue #73: the pane asks for a render only when something it draws changed.
const T0 = Date.UTC(2026, 11, 21, 12, 0, 0);

function loaded(): Model {
  let m = reduce(initialModel(), { type: 'binary', binary: 'present' });
  m = reduce(m, { type: 'round', answers: { summary: fixture('summary'), tools: fixture('tools') }, answered: ['summary', 'tools'] });
  return { ...m, open: true };
}

test('needsRender: bookkeeping alone draws nothing', () => {
  const m = loaded();
  assert.equal(needsRender(m, reduce(m, { type: 'tick', at: T0 + 10_000, ok: true })), false, 'tick');
  assert.equal(needsRender(m, { ...m, renderedAt: T0 }), false, 'renderedAt');
  assert.equal(needsRender(m, { ...m, usageAt: T0 }), false, 'usageAt');
  assert.equal(needsRender(m, reduce(m, { type: 'breakdown.read', at: T0 })), false, 'lastBreakdownAt');
  assert.equal(needsRender(m, reduce(m, { type: 'coach.toasted', key: 'A01:1', turn: 1 })), false, 'coachToasted');
  assert.equal(needsRender(m, m), false, 'the same model');

  assert.equal(needsRender(m, reduce(m, { type: 'query', verb: 'tools', data: { tools: [] } })), true, 'a new answer');
  assert.equal(needsRender(m, { ...m, view: 'files' }), true, 'view');
  assert.equal(needsRender(m, reduce(m, { type: 'stale', stale: true })), true, 'stale');
});

test('MODEL_KEYS names every key of a model', () => {
  assert.deepEqual(Object.keys(initialModel()).sort(), Object.keys(MODEL_KEYS).sort());
});

test('reduce: a round with nothing new is the same model', () => {
  const m = loaded();
  assert.equal(reduce(m, { type: 'round', answers: {}, answered: [] }), m);
  assert.equal(reduce(m, { type: 'round', answers: {}, answered: ['tools'] }), m, 'an answer already applied, no error to clear');

  // A verb that failed and answers its old text again: the error goes, the answer stays the same object.
  const failed = reduce(m, { type: 'query.failed', verb: 'tools', error: 'exit 2' });
  const again = reduce(failed, { type: 'round', answers: {}, answered: ['tools'] });
  assert.equal(again.queryErrors.tools, undefined);
  assert.equal(again.query, failed.query);
  assert.equal(needsRender(failed, again), true, 'the footer line goes');
});

test('reduce: usage with the same figures changes only usageAt', () => {
  const usage: SessionUsage = { startedAt: T0, context: { tokens: 1000, window: 200_000 }, rateLimits: [] };
  const m1 = reduce(loaded(), { type: 'usage', usage, at: T0 });
  const same = JSON.parse(JSON.stringify(usage)) as SessionUsage;
  const m2 = reduce(m1, { type: 'usage', usage: same, at: T0 + 5000 });
  assert.equal(needsRender(m1, m2), false);
  assert.equal(m2.usage, m1.usage, 'the figures stay the same object');
  assert.equal(m2.usageAt, T0 + 5000);
  assert.equal(m2.query, m1.query);

  const moved = reduce(m2, { type: 'usage', usage: { ...same, context: { tokens: 2000, window: 200_000 } }, at: T0 + 6000 });
  assert.equal(needsRender(m2, moved), true);
});
