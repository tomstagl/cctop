import { S, _, seg, sp, len, lr, padL, padR, usd, sum, secs, prose, indent, next, PUSH, keys, P, MARK, calmRow, calmHead, calmCols, RULE, cellbar, sheet, TURNS, axis, bricks, stack, leads } from '../kit.mjs'
// ---- what the log says, worked out from the sample
const calls = S.tools.calls_per_turn, total = S.tools.total, allEvents = S.events.total
let cur = 0
const ev = S.events.rows.map(([at, kind, text]) => { const m = /^turn (\d+)/.exec(kind); if (m) cur = +m[1]; return { at, kind, text, turn: cur } })
const find = (kind, part) => ev.find(e => e.kind === kind && e.text.includes(part))
const testFail = find('bash', 'failed'), testPass = find('bash', 'passed'), helperFail = find('agent', 'failed')
const push = find('bash', 'denied'), commit = find('git', 'commit'), limit = find('limit', '%'), helperStart = find('agent', 'started')
const turns = ev.filter(e => /^done in/.test(e.text)).map(e => { const [, took, cost] = /done in ([\d:]+), \$([\d.]+)/.exec(e.text); return { n: e.turn, took, s: secs(took), cost: +cost, end: e.at, calls: calls[e.turn - 1] } })
const last = turns.at(-1), longest = Math.max(...turns.map(t => t.s)), firstBad = testFail.turn
const before = n => sum(calls.slice(0, n - 1))
const ALL = ['a', `All ${allEvents} events`], go = keys(P, ALL)
const OPEN = 'act', SOLVED = 'r5'                           // the same two colours in the wall and in the timeline

// ---- 1 Calm rows
const said = { 11: 'tests failed', 12: 'tests passed', 13: 'push denied', 14: 'one helper runs' }
const calm = [
  calmHead(MARK.bad, 'git push denied', `${push.at}, turn ${push.turn}`),
  [sp(2), seg('It needs your approval. Not tried again since.', 'dim')],
  ...indent(next(PUSH, 56)),
  _,
  [sp(2), ...go],
  _, _,
  [sp(2), seg('Solved', 'dim')],
  [seg('✓ ', 'good b'), seg(`Tests and the helper running them failed, ${testFail.at} to ${helperFail.at}`)],
  [sp(2), seg(`Claude fixed the code, and the tests passed at ${testPass.at}.`, 'dim')],
  _, _,
  calmCols('Last turns', 'Took'),
  ...[...turns].reverse().flatMap((t, i) => [...(i ? [_] : []), calmRow(`Turn ${t.n}`, t.took, t.s / longest, said[t.n])]),
]

// ---- 2 Warm hero: the open problem is the number, the wall shows how rare failures are
const hero = (() => {
  const PER = 15, at = f => before(f.turn) + Math.round(calls[f.turn - 1] / 2)      // the turn is known, the place inside it is not
  const tile = i => i === at(push) ? seg(' ✗ ', 'oninv bg:act b') : i === at(testFail) ? seg(' ✓ ', `oninv bg:${SOLVED} b`) : seg('▆▆▆', 'r1')
  const head = sheet(5); head.big(0, 0, '1'); head.put(3, 9, 'thing waits for you', 'ink b'); head.put(4, 9, `git push needs your approval, since ${push.at}`)
  const wall = Array.from({ length: Math.ceil(total / PER) }, (__, r) => Array.from({ length: Math.min(PER, total - r * PER) }, (__, c) => [...(c ? [sp(1)] : []), tile(r * PER + c)]).flat())
  wall.at(-1).push(seg(` now, turn ${last.n}`, 'dim'))
  return [...head.rows(), _, _, ...wall, _,
    [seg(`One tile is one tool call, oldest first. 2 of ${total} failed:`, 'dim')],
    [seg(' ✓ ', `oninv bg:${SOLVED} b`), seg(' tests, solved   ', 'dim'), seg(' ✗ ', 'oninv bg:act b'), seg(' git push, open', 'dim')],
    _, _, ...next(PUSH), _, go]
})()

// ---- 3 Plain words
const plain = [
  ...prose('*One thing is stuck: git push.*'),
  _,
  ...prose(`It was denied at *${push.at}*, because it needs your approval. Claude has not tried it again.`),
  _,
  ...prose(`The tests failed at ${testFail.at}, but they passed at ${testPass.at} after two edits, so nothing is left to do there.`),
  _,
  ...prose(`The newest turn, number ${last.n}, ended at ${last.end} after ${parseInt(last.took)} minutes. The helper “Review the diff” is still running.`),
  _, _,
  ...next(PUSH),
  _,
  go,
]

// ---- 4 Ledger
const maxCost = Math.max(...S.turn_cost_usd)
const line = ({ mark, at = '', what, res = '', took = '', cost = '', st = 'ink', rs = 'dim', bar }) => [mark ? seg(mark[0] + ' ', mark[1]) : sp(2), seg(padR(at, 7), 'dim'), seg(padR(what, 22), st), seg(padR(res, 12), rs), seg(padL(took, 4), st), seg(padL(cost, 7), st), ...(bar ? [sp(1), ...cellbar(bar, 5)] : [])]
const led = e => {
  if (e === testFail) return { what: 'cargo test', res: 'failed' }
  if (e === testPass) return { what: 'cargo test', res: 'passed', took: '0:41' }
  if (e === helperFail) return { what: 'helper: run tests', res: 'failed', took: '3:22' }
  if (e === helperStart) return { what: 'helper: review diff', res: 'running' }
  if (e === push) return { mark: MARK.bad, what: 'git push denied', res: 'needs you', st: 'ink b', rs: 'act b' }
  if (e === commit) return { what: 'git commit', res: 'done' }
  if (e === limit) return { what: '5-hour limit', res: 'over 40%' }
  const [f, a, d] = e.text.split(' '); return { what: f, res: [a, d && d.replace('-', '−')].filter(Boolean).join(' ') }
}
const ledger = [
  [sp(2), seg(padR('Time', 7) + padR('What', 22) + padR('Result', 12) + padL('Took', 4) + padL('Cost', 7), 'dim')],
  RULE,
  ...[...turns].reverse().flatMap((t, i) => [...(i ? [_] : []),
    line({ at: t.end, what: `Turn ${t.n}`, res: `${t.calls} calls`, took: t.took, cost: usd(t.cost), st: 'ink b', bar: t.cost / maxCost }),
    ...ev.filter(e => e.turn === t.n && !e.kind.startsWith('turn')).reverse().map(e => { const r = led(e); return line({ at: e.at, ...r, what: '  ' + r.what }) })]),
  _,
  line({ what: `Turns 1 to ${firstBad - 1}`, res: `${before(firstBad)} calls`, cost: usd(sum(S.turn_cost_usd.slice(0, firstBad - 1))) }),
  line({ what: 'All', res: `${total} calls`, took: S.session.duration, cost: usd(S.session.spent_usd), st: 'ink b', rs: 'ink b' }),
  _,
  [sp(2), ...go],
]

// ---- 5 Timeline: one brick is one tool call, only the failed one is coloured
const timeline = [
  ...prose(`*Fine until turn ${firstBad}; one thing is still open: git push*`, 60),
  [seg('Tool calls in each turn. ', 'dim'), seg('██', SOLVED), seg(' failed, solved  ', 'dim'), seg('██', OPEN), seg(' failed, open', 'dim')],
  _,
  ...bricks(calls.map((n, i) => i + 1 === push.turn ? stack([n - 1, 'r1'], [1, OPEN]) : i + 1 === testFail.turn ? stack([n - 1, 'r1'], [1, SOLVED]) : stack([n, 'r1'])), 7),
  axis([testFail.turn, testPass.turn, push.turn]),
  ...leads([
    { turn: testFail.turn, mark: ['✗', 'dim b'], title: 'Tests and their helper failed', sub: `${testFail.at} and ${helperFail.at}` },
    { turn: testPass.turn, mark: MARK.ok, title: 'Tests passed, then a commit', sub: `${testPass.at} and ${commit.at}` },
    { turn: push.turn, mark: MARK.bad, title: 'git push denied', sub: `${push.at}, needs your approval`, open: true }], 1),
  _,
  ...next(PUSH),
  _,
  go,
]

export default [
  { name: 'Calm rows', idea: 'The one open problem first, then what got solved, then the last turns.', good_for: 'A quick glance that answers: do I have to do something?', gives_up: 'Single edits and commands are one key press away.', empty: 'Nothing has happened yet; the first tool call shows up here.', rows: calm },
  { name: 'Warm hero', idea: 'A big number says how many things wait for you, and a wall of tiles shows how rare failures are.', good_for: 'Seeing at once whether you are needed.', gives_up: 'Times and costs of single turns.', empty: 'A big 0, and no tiles yet; the wall grows with the first tool call.', rows: hero },
  { name: 'Plain words', idea: 'A short note on what happened and what is still stuck.', good_for: 'Coming back after a break.', gives_up: 'You read instead of scan, and there is no chart.', empty: 'Nothing to tell yet, the session has just started.', rows: plain },
  { name: 'Ledger', idea: 'The log, newest first, grouped by turn, with result, time and cost.', good_for: 'People who want to check every event of the last turns.', gives_up: 'It is the densest of the five.', empty: 'The column heads stay, with “no events yet” below them.', rows: ledger },
  { name: 'Timeline', idea: 'All turns side by side, with a line from each turn where something happened.', good_for: 'Seeing when the trouble began, and what is still open.', gives_up: 'Several events in one turn share one line.', empty: 'An empty axis that says “turn 1 has not started yet”.', rows: timeline },
]

// ---------------------------------------------------------------- version 2 in a long session: 1240 calls, 50 of them failed (invented)
export const mix = (() => {
  const PER = 15, EACH = 20, CALLS = 1240, n = CALLS / EACH, failedIn = { 4: 2, 9: 1, 10: 3, 17: 4, 18: 6, 19: 5, 26: 1, 33: 3, 34: 7, 35: 4, 41: 1, 47: 2, 48: 4, 53: 1, 55: 2, 59: 3, 60: 1 }, open = [53, 55, 59, 60]
  const causes = { open: [['git push', 'needs your approval', 4], ['npm install', 'no network', 3]], solved: [['cargo test', 'passed since', 28], ['Edit', 'worked on a later try', 11], ['3 more causes', '', 4]] }
  const all = sum(Object.values(failedIn)), listed = sum([...causes.open, ...causes.solved].map(c => c[2])), openN = sum(causes.open.map(c => c[2]))
  if (all !== 50 || listed !== 50 || sum(open.map(i => failedIn[i])) !== openN) throw new Error(`the failures do not add up: ${all}, ${listed}, ${openN}`)
  const tile = i => failedIn[i] ? seg(` ${failedIn[i]} `, `oninv bg:${open.includes(i) ? 'act' : SOLVED} b`) : seg('▆▆▆', 'r1')
  const head = sheet(5); head.big(0, 0, String(causes.open.length)); head.put(3, 9, 'things wait for you', 'ink b'); head.put(4, 9, `50 failures in ${CALLS} calls, ${50 - openN} of them solved`, 'dim')
  const wall = Array.from({ length: Math.ceil(n / PER) }, (__, r) => Array.from({ length: Math.min(PER, n - r * PER) }, (__, c) => [...(c ? [sp(1)] : []), tile(r * PER + c)]).flat())
  wall.at(-1).push(seg(' now', 'dim'))
  const row = (m, [what, why, k]) => [seg(...m), sp(1), seg(padR(what, 15), m === MARK.bad ? 'ink b' : 'ink'), seg(padR(why, 24), 'dim'), seg(padL(`${k} times`, 10))]
  return { name: 'Warm hero with 50 issues', idea: 'Version 2 in a long session. The wall keeps its size: one tile now stands for 20 calls and shows how many of them failed. Below it, the same failure is listed once, with a count.', good_for: 'Fifty failures read as five lines, and the big number still says only what needs you.', gives_up: 'The single failures; the a button shows all of them.', empty: 'A big 0, and no tiles yet; the wall grows with the first tool call.', rows: [
    ...head.rows(), _, ...wall, _,
    [seg(`One tile is ${EACH} calls; the number says how many failed.`, 'dim')],
    [seg('   ', `oninv bg:${SOLVED} b`), seg(' all solved   ', 'dim'), seg('   ', 'oninv bg:act b'), seg(' something is still open', 'dim')],
    _,
    [seg('Waiting for you', 'ink b')], ...causes.open.map(c => row(MARK.bad, c)),
    _,
    [seg('Solved', 'dim')], ...causes.solved.map(c => row(MARK.ok, c)),
    _,
    keys(P, ['a', 'All 50 failures']) ] } })()
