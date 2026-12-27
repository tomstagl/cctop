import { test } from 'node:test';
import assert from 'node:assert/strict';
import { initialModel, reduce, type Model } from '../../plugin/hooks/model';
import { MINUTES, SECONDS, ageAgo, ageCountdown, ageLong, agesOf, shownClock } from '../../plugin/hooks/views/format';

// The pane's own ages follow the rule of src/clock.rs (`Ages`): whole minutes
// while the shown clock moves by the minute, seconds otherwise. The table is
// `ages_print_seconds_or_whole_minutes`, row by row.
test('ages: by the minute and by the second, as src/clock.rs prints them', () => {
  for (const [ms, ago, long] of [
    [0, '<1m', '<1m'],
    [8_000, '<1m', '<1m'],
    [59_999, '<1m', '<1m'],
    [60_000, '1m', '1m'],
    [252_000, '4m', '4m'],
    [2_460_000, '41m', '41m'],
    [7_800_000, '2h10', '2h 10m'],
  ] as const) {
    assert.equal(ageAgo(MINUTES, ms), ago, String(ms));
    assert.equal(ageLong(MINUTES, ms), long, String(ms));
  }
  assert.equal(ageAgo(SECONDS, 8_000), '8s');
  assert.equal(ageLong(SECONDS, 48_000), '0:48');
  assert.equal(ageLong(SECONDS, 7_800_000), '2h 10m');
  assert.equal(ageAgo(MINUTES, -5_000), '<1m');
});

test('ageCountdown: minutes under a minute read <1m, seconds otherwise', () => {
  assert.equal(ageCountdown(MINUTES, 30_000), '<1m');
  assert.equal(ageCountdown(SECONDS, 30_000), '30s');
  assert.equal(ageCountdown(MINUTES, 9_000_000), '2h 30m');
  assert.equal(ageCountdown(MINUTES, 0), 'now');
  assert.equal(ageCountdown(SECONDS, 0), 'now');
});

const T = Date.UTC(2026, 11, 21, 12, 0, 0);

function withClock(step: number | null | undefined, from: Model = initialModel()): Model {
  const clock = step === undefined ? {} : { clock: { now_ms: T, step_ms: step, from_ms: T - 600_000 } };
  return reduce(from, { type: 'query', verb: 'summary', data: { ...clock } });
}

test('agesOf and shownClock follow summary.clock', () => {
  const idle = withClock(60_000);
  assert.equal(agesOf(idle).minutes, true);
  assert.equal(shownClock(idle, T + 42_000), T);

  const warm = withClock(5000);
  assert.equal(agesOf(warm).minutes, false);
  assert.equal(shownClock(warm, T + 42_000), T + 42_000);

  for (const m of [withClock(null), withClock(undefined), initialModel()]) {
    assert.equal(agesOf(m).minutes, false);
    assert.equal(shownClock(m, T + 42_000), T + 42_000);
  }

  // A running main turn keeps seconds and the render's own clock.
  const busy = withClock(60_000, reduce(initialModel(), { type: 'turn.start', at: T }));
  assert.equal(busy.turn.state, 'busy');
  assert.equal(agesOf(busy).minutes, false);
  assert.equal(shownClock(busy, T + 42_000), T + 42_000);
});

// A turn that waits on the person is not busy (src/clock.rs `busy()`): the
// answer's clock moves by the minute and the pane's own ages print whole
// minutes, as the TUI does, not a seconds figure that stands still.
test('a turn waiting on the person reads by the minute, as src/clock.rs does', () => {
  const started = reduce(initialModel(), { type: 'turn.start', at: T });
  const waiting = withClock(60_000, reduce(started, { type: 'session.state', status: 'waiting' }));
  assert.equal(waiting.turn.state, 'waiting');
  assert.equal(agesOf(waiting).minutes, true);
  assert.equal(shownClock(waiting, T + 42_000), T);
  assert.equal(ageAgo(agesOf(waiting), 55_000), '<1m');
});
