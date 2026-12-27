import { S, _, seg, sp, padL, padR, sum, prose, indent, next, PUSH, keys, P, MARK, calmRow, calmHead, calmCols, RULE, cellbar, sheet, axis, bricks, stack, leads } from '../kit.mjs'
const T = S.tools, TOOLS = T.rows, BIG = T.largest_results
const CTX = sum(TOOLS.map(t => t.to_context_k)), WIN = S.context.used_k, SHARE = Math.round(CTX / WIN * 100)
const of = name => TOOLS.find(t => t.tool === name), name = t => t.tool === 'Agent' ? 'Helper' : t.tool
const [F1, F2] = T.failed_in_turns                        // cargo test, git push
const rest = CTX - sum(BIG.map(b => b.k)), restN = T.total - BIG.length
const verb = b => b.tool === 'Read' ? 'read' : 'run'
const top2 = BIG[0].k + BIG[1].k
const go = keys(P)

/* ---------- 1 calm rows ---------- */
const calm = [
  calmHead(MARK.bad, 'git push denied', `turn ${F2}`),
  ...indent(next(PUSH, 56)),
  _,
  [sp(2), ...go],
  _, _,
  calmCols('Tool', 'Calls', 'Usual time'),
  ...TOOLS.flatMap(t => [calmRow(name(t), String(t.calls), t.calls / TOOLS[0].calls, t.p50)]),
  _, _,
  calmCols('Result', 'Tokens', ''),
  ...BIG.map(b => calmRow(b.what, b.k + 'k', b.k / BIG[0].k, `${verb(b)} in turn ${b.turn}`)),
  calmRow('Everything else', rest + 'k', null, `${restN} results`),
  _, _,
  [seg('✓ ', 'good b'), seg(`cargo test failed in turn ${F1} and passed in turn 12`)],
]

/* ---------- 2 warm hero: one bar for each large result ---------- */
const hero = (() => {
  const head = sheet(5); head.big(0, 0, CTX + 'k'); head.put(3, 32, 'tokens from tools', 'ink b'); head.put(4, 32, `${SHARE}% of the ${WIN}k in context`, 'dim')
  const items = [...BIG.map((b, i) => [b.what, `one ${verb(b)}, turn ${b.turn}`, b.k, ['r6', 'r5', 'r4'][i]]), ['Everything else', `${restN} small results`, rest, 'r1']]
  // two rows of words and bar, the bar one and a half rows high
  const bar = (k, st) => { const n = Math.round(k / rest * 60); return [[seg('█'.repeat(n), st)], [seg('▀'.repeat(n), st)]] }
  return [...head.rows(), _,
    ...items.flatMap(([n, sub, k, st]) => { const r = sheet(1); r.put(0, 0, n, 'ink b'); r.put(0, n.length + 2, sub, 'dim'); r.right(0, 60, k + 'k', 'ink b'); return [...r.rows(), ...bar(k, st)] }),
    _,
    [seg(...MARK.bad), sp(1), seg('git push denied', 'ink b'), seg(`, in turn ${F2}`, 'dim')],
    ...next(PUSH), _, go]
})()

/* ---------- 3 plain words ---------- */
const bash = of('Bash')
const plain = [
  ...prose(`*${T.total} tool calls, and ${T.total - T.failed} went fine.*`),
  _,
  ...prose(`Two failed. *git push* was denied in turn ${F2}, because it needs your approval. *cargo test* broke in turn ${F1}, but it passed one turn later.`),
  _,
  ...prose(`What the tools sent back fills *${CTX}k of the ${WIN}k tokens* in the context. Just two results make up ${top2}k: reading *src/state.rs* and the failed test run.`),
  _,
  ...prose(`Reading, searching and editing take no time. Shell commands usually take ${bash.p50}, but one held up turn 11 for 2m\u00a040s.`),
  _, _,
  ...next(PUSH),
  _,
  go,
]

/* ---------- 4 ledger ---------- */
const maxC = Math.max(...TOOLS.map(t => t.calls)), maxK = Math.max(...TOOLS.map(t => t.to_context_k))
const tail = (k, max = maxK) => [seg(padL(k + 'k', 8)), sp(1), ...cellbar(k / max, 7)]
const ledger = [
  [sp(2), seg(padR('Tool', 7) + padL('Calls', 5) + ' '.repeat(8) + padL('Failed', 6) + padL('Usual', 8) + padL('Slow', 8) + padL('Context', 8), 'dim')],
  RULE,
  ...TOOLS.map(t => [sp(2), seg(padR(name(t), 7)), seg(padL(String(t.calls), 5)), sp(1), ...cellbar(t.calls / maxC, 7), seg(padL(t.failed ? String(t.failed) : '·', 6), t.failed ? 'act b' : 'dim'), seg(padL(t.p50, 8)), seg(padL(t.p95, 8)), ...tail(t.to_context_k)]),
  [sp(2), seg(padR('All', 7) + padL(String(T.total), 5), 'ink b'), sp(8), seg(padL(String(T.failed), 6), 'ink b'), sp(16), seg(padL(CTX + 'k', 8), 'ink b')],
  _, _,
  [sp(2), seg(padR('Largest results', 28) + padR('Turn', 14) + padL('Context', 8), 'dim')],
  RULE,
  ...BIG.map(b => [sp(2), seg(padR(b.what, 28)), seg(padR(String(b.turn), 14)), ...tail(b.k, BIG[0].k)]),
  _, _,
  [sp(2), seg(padR('Failed', 28) + padR('Turn', 6) + 'Result', 'dim')],
  RULE,
  [seg('✗ ', 'act b'), seg(padR('git push', 28), 'ink b'), seg(padR(String(F2), 6)), seg('needs your approval')],
  [seg('✓ ', 'good b'), seg(padR('cargo test', 28)), seg(padR(String(F1), 6)), seg('passed in turn 12', 'dim')],
  _,
  [sp(2), seg('Slow: 1 call in 20 takes this long or longer.', 'dim')],
  _,
  [sp(2), ...go],
]

/* ---------- 5 timeline: tokens the tools added in each turn ---------- */
const timeline = (() => {
  const per = T.to_context_k_per_turn, one = t => BIG.find(b => b.turn === t)?.k ?? 0, unit = 2, R = 8
  const s = sheet(R)
  s.paste(0, 0, bricks(per.map((k, i) => stack([Math.round(one(i + 1) / unit), 'r5'], [Math.round(k / unit) - Math.round(one(i + 1) / unit), 'r2'])), R))
  const byTurn = [...BIG].sort((a, b) => a.turn - b.turn)
  return [
    [seg(`Three results brought in ${sum(BIG.map(b => b.k))}k of the ${CTX}k tokens`, 'ink b')],
    [seg('Tokens the tools added in each turn. ', 'dim'), seg('██', 'r5'), seg(' one large result', 'dim')],
    _,
    ...s.rows(),
    axis(byTurn.map(b => b.turn)),
    ...leads(byTurn.map(b => ({ turn: b.turn, mark: ['●', 'dim'], title: b.what, sub: { 'docs/metrics.md': `${b.k}k in one read`, 'src/state.rs': `${b.k}k in one read`, 'cargo test': `${b.k}k of output, the run that failed` }[b.what] })), 1),
    _,
    [seg(...MARK.bad), sp(1), seg('git push denied', 'ink b'), seg(`, in turn ${F2}`, 'dim')],
    ...next(PUSH),
    _,
    go,
  ]
})()

export default [
  { name: 'Calm rows', idea: 'The open failure first, then one quiet row per tool and per large result.', good_for: 'A quick look to see whether anything needs you.', gives_up: 'The slowest times and when things happened.', empty: 'One line: "No tool calls yet."', rows: calm },
  { name: 'Warm hero', idea: 'One thick bar for each of the three largest results, and one for everything else.', good_for: 'Seeing at once which single result filled the context.', gives_up: 'Speed, and the number of calls per tool.', empty: 'The big number is 0, with "Nothing has come back from a tool yet."', rows: hero },
  { name: 'Plain words', idea: 'A short note that says what failed, what filled the context and what was slow.', good_for: 'People who do not want to read a chart.', gives_up: 'Comparing tools side by side.', empty: 'One sentence: "Claude has not used a tool yet."', rows: plain },
  { name: 'Ledger', idea: 'Every tool in one aligned table, with the largest results and the failures below.', good_for: 'People who want every number at once.', gives_up: 'A single message; you have to find it yourself.', empty: 'The table headings with one row: "no tool calls yet".', rows: ledger },
  { name: 'Timeline', idea: 'The tokens tools added in each turn, with lines down to the three results that stand out.', good_for: 'Finding the turn that filled the context, and what did it.', gives_up: 'The numbers for each tool; what went wrong when is in Events.', empty: 'The turn axis without columns and "No tool calls yet."', rows: timeline },
]

// ---------------------------------------------------------------- version 5 plus what to do about each large result
export const mix = { name: 'Timeline with advice', idea: 'Version 5, and for each large result one line that says what to do next time. The r button hands that advice to Claude.', good_for: 'Seeing what filled the context, and stopping it from happening again.', gives_up: 'The chart is two rows lower, and the numbers for each tool stay one key away.', empty: 'Without large results the advice is left out, and the chart stays.', rows: (() => {
  const per = T.to_context_k_per_turn, one = t => BIG.find(b => b.turn === t)?.k ?? 0, unit = 2.5, byTurn = [...BIG].sort((a, b) => a.turn - b.turn)
  const todo = { 'docs/metrics.md': 'search first, then read only that part', 'src/state.rs': 'read the lines you need, not the whole file', 'cargo test': 'show only the tests that failed' }
  return [
    [seg(`Three results brought in ${sum(BIG.map(b => b.k))}k of the ${CTX}k tokens`, 'ink b')],
    [seg('Tokens the tools added in each turn. ', 'dim'), seg('██', 'r5'), seg(' one large result', 'dim')],
    _,
    ...bricks(per.map((k, i) => { const b = Math.round(one(i + 1) / unit); return stack([b, 'r5'], [Math.round(k / unit) - b, 'r2']) }), 6),
    axis(byTurn.map(b => b.turn)),
    ...leads(byTurn.map(b => ({ turn: b.turn, mark: ['●', 'dim'], title: b.what, sub: b.tool === 'Read' ? `${b.k}k in one read` : `${b.k}k of output` }))),
    _,
    [seg('What to do next time', 'accent b')],
    ...byTurn.map(b => [seg(padR(b.what, 16), 'ink b'), seg(todo[b.what])]),
    _,
    keys(['r', 'Tell Claude to read less']),
    _,
    [seg(...MARK.bad), sp(1), seg('git push denied', 'ink b'), seg(`, in turn ${F2}`, 'dim'), sp(3), ...keys(['p', 'Push again'])],
  ] })() }
