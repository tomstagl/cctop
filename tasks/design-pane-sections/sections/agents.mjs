import { S, _, seg, sp, lr, padL, padR, usd, sum, columns, prose, indent, next, keys, MCP, MARK, calmRow, calmHead, calmCols, RULE, cellbar, sheet, axis, bricks, stack, leads } from '../kit.mjs'
const A = S.agents
const secsOf = t => { const m = t.match(/(\d+)m (\d+)s/); return +m[1] * 60 + +m[2] }
const dur = s => `${Math.floor(s / 60)}m ${String(s % 60).padStart(2, '0')}s`
const by = st => A.rows.find(r => r.state === st)
const failed = by('failed'), running = by('running'), done = by('done'), order = [failed, running, done]
const login = A.mcp.find(m => m.state === 'needs login'), fine = A.mcp.find(m => m.state === 'connected')
const M = { done: MARK.ok, failed: MARK.bad, running: MARK.run }
const maxUsd = Math.max(...A.rows.map(r => r.usd))
// the turn whose events hold the first passing test run after the failure
const passTurn = (() => { let t = 0, after = false; for (const [, k, what] of S.events.rows) {
  if (k.startsWith('turn') && what === 'started') t = +k.slice(5)
  if (k === 'agent' && /failed/.test(what)) after = true
  if (after && /cargo test passed/.test(what)) return t } })()
const LOGIN = `type */mcp* and log in to ${login.server}.`, go = keys(MCP)
const need = [seg('◆ ', 'watch b'), seg(`${login.server} needs a login`, 'ink b')]

// 1 ---------------------------------------------------------------- calm rows
const calm = [
  calmHead(MARK.look, `${login.server} needs a login`),
  ...indent(next(LOGIN, 56)),
  _,
  [sp(2), ...go],
  _, _,
  calmCols('Helper', 'Cost', 'State'),
  ...order.flatMap((r, i) => [...(i ? [_] : []),
    calmRow(r.name, usd(r.usd), r.usd / maxUsd, [[r.state, r.state === 'failed' ? 'act' : 'ink'], [`, ${r.time}`, 'dim']], { mark: M[r.state] }),
    [sp(2), seg(`${r.model}, turn ${r.turn}`, 'dim')]]),
  _,
  calmRow('All 3', usd(A.cost_usd), null, `${A.share_of_spend_pct}% of the spend`),
  _, _,
  calmCols('Server', '', 'State'),
  calmRow(login.server, '', null, 'needs login', { mark: MARK.look, hot: true }),
  calmRow(fine.server, '', null, 'connected', { mark: MARK.ok }),
]

// 2 ---------------------------------------------------------------- warm hero
const hero = (() => {
  const H = 7, W = 18, s = sheet(5 + 1 + H + 1 + 3), y = 6
  s.big(0, 0, usd(A.cost_usd)); s.put(3, 37, 'for 3 helpers', 'ink b'); s.put(4, 37, `${A.share_of_spend_pct}% of this session`, 'dim')
  const cols = A.rows, style = r => r.state === 'failed' ? 'act' : r.usd > .3 ? 'r4' : 'r2'
  s.paste(y, 0, columns(cols.map(r => r.usd), H, W, 3, i => style(cols[i])))
  cols.forEach((r, i) => { const x = i * (W + 3), [g, st] = M[r.state]
    s.put(y + H, x, usd(r.usd), 'ink b'); s.put(y + H + 1, x, r.name); s.put(y + H + 2, x, g, st); s.put(y + H + 2, x + 2, r.state === 'running' ? 'still running' : r.state, r.state === 'failed' ? 'act b' : 'dim') })
  return [...s.rows(), _, need, ...next(LOGIN), _, go]
})()

// 3 --------------------------------------------------------------- plain words
const nb = x => x.replace(/ /g, '\u00a0')   // keeps a time or a model name on one line
const plain = [
  ...prose('*One of your 3 helpers failed, but the tests pass now.*'),
  _,
  ...prose(`“${failed.name}” gave up in turn ${failed.turn}, after *${nb(failed.time)}* and *${usd(failed.usd)}*. Claude fixed the code and ran the tests itself in ${nb('turn ' + passTurn)}.`),
  _,
  ...prose(`“${running.name}” is still working. It has run for ${nb(running.time)} and cost *${usd(running.usd)}* so far, the most of the three. It runs on ${nb(running.model)}.`),
  _,
  ...prose(`“${done.name}” finished in turn ${done.turn}. It made ${done.calls} tool calls and sent back about ${nb(done.returned_k + 'k tokens')}.`),
  _,
  ...prose(`All three together cost *${usd(A.cost_usd)}*, ${A.share_of_spend_pct}% of what you spent in this session.`),
  _,
  ...prose(`The ${login.server} server is waiting for you to log in. Until then, Claude cannot use it.`),
  _, _,
  ...next(LOGIN),
  _,
  go,
]

// 4 -------------------------------------------------------------------- ledger
const line = (mark, name, time, cost, bar, calls, back, st = 'ink') => [mark ? seg(mark[0] + ' ', mark[1]) : sp(2), seg(padR(name, 19), st), seg(padL(time, 7), st), seg(padL(cost, 7), st), sp(1), ...(bar === null ? [sp(7)] : cellbar(bar, 7)), seg(padL(calls, 5), st), seg(padL(back, 12), st)]
const led = [
  [sp(2), seg(padR('Helper', 19) + padL('Time', 7) + padL('Cost', 7) + ' '.repeat(8) + padL('Calls', 5) + padL('Sent back', 12), 'dim')],
  RULE,
  ...order.flatMap(r => [line(M[r.state], r.name, r.time, usd(r.usd), r.usd / maxUsd, String(r.calls), r.returned_k ? r.returned_k + 'k tokens' : 'not yet'),
    [sp(2), seg(r.state, r.state === 'failed' ? 'act' : 'dim'), seg(`, ${r.model}, turn ${r.turn}`, 'dim')], _]),
  line(null, 'All 3', dur(sum(A.rows.map(r => secsOf(r.time)))), usd(A.cost_usd), null, String(sum(A.rows.map(r => r.calls))), sum(A.rows.map(r => r.returned_k)) + 'k tokens', 'ink b'),
  _, _,
  [sp(2), seg(padR('Server', 19) + padR('State', 21) + padL('Calls', 6), 'dim')],
  RULE,
  ...[login, fine].map(m => { const bad = m === login
    return [seg(...(bad ? MARK.look : MARK.ok)), sp(1), seg(padR(m.server, 19), bad ? 'ink b' : 'ink'), seg(padR(m.state, 21), bad ? 'watch' : 'ink'), seg(padL(String(m.calls), 6))] }),
  _, _,
  ...indent(next(LOGIN, 56)),
  _,
  [sp(2), ...go],
]

// 5 ------------------------------------------------------------------ timeline
const costs = S.turn_cost_usd, R = 8, unit = Math.max(...costs) / (2 * R)
const cols = costs.map((c, i) => { const a = A.rows.find(r => r.turn === i + 1), n = Math.round(c / unit), k = a ? Math.max(1, Math.round(a.usd / unit)) : 0
  return stack([k, a === failed ? 'act' : 'r3'], [n - k, 'track']) })
const timeline = [
  ...prose(`*One helper failed in turn ${failed.turn}; the tests passed in turn ${passTurn}*`),
  [seg('What each turn cost. ', 'dim'), seg('██', 'r3'), seg(' a helper ', 'dim'), seg('██', 'act'), seg(' a helper that failed', 'dim')],
  _,
  ...bricks(cols, R),
  axis(A.rows.map(r => r.turn)),
  ...leads([done, failed, running].map(r => ({ turn: r.turn, mark: M[r.state], title: r.name + (r === running ? ', still running' : r === failed ? ' failed' : ''), sub: `${r.time}, ${usd(r.usd)}${r === running ? ' so far' : ''}` })), 1),
  _,
  need,
  ...next(LOGIN),
  _,
  go,
]

export default [
  { name: 'Calm rows', idea: 'The login that waits for you first, then one helper per row with a short bar for its cost.', good_for: 'A quick look to see if anyone needs you.', gives_up: 'Tool calls and the size of each answer are not shown.', empty: 'One line: "No helpers yet, and all servers are ready."', rows: calm },
  { name: 'Warm hero', idea: 'What the helpers cost, as one big number and one block for each helper; only a failed one is red.', good_for: 'Seeing at once which helper took the money.', gives_up: 'Time, model and turn are left out.', empty: 'The space stays empty with one line, “Helpers show up here when Claude starts one.”', rows: hero },
  { name: 'Plain words', idea: 'A short note says who failed, who is working and what to do next.', good_for: 'People who do not want to read a chart or a table.', gives_up: 'Comparing numbers takes longer, and many helpers would need a shorter note.', empty: '“Claude has not started any helpers in this session, and no server needs you.”', rows: plain },
  { name: 'Ledger', idea: 'Every number in one table, with a solid bar for the cost.', good_for: 'Comparing time, cost and calls across helpers.', gives_up: 'It does not show when each helper ran.', empty: 'The table head stays, with one line below it: “no helpers yet”.', rows: led },
  { name: 'Timeline', idea: 'The 14 turns side by side, with each helper hanging from the turn that started it.', good_for: 'Seeing when a helper ran and how much of that turn it cost.', gives_up: 'Model names are left out, and many helpers in one turn must share a label.', empty: 'The turn chart stays in grey, with “no helpers in these turns” below it.', rows: timeline },
]

// ---------------------------------------------------------------- version 5 plus the team, a workflow run and background tasks
// invented like the sample; cctop reads all of it already (query agents: teammates, team, workflow rows, tasks)
const TEAM = [['●', 'accent', 'parser', 'Sonnet 5.5', 'working', '212k', 1.85], ['●', 'accent', 'tests', 'Haiku 5.5', 'working', '88k', .22], ['✓', 'good b', 'review', 'Opus 5.5', 'finished', '64k', .93]]
export const mix = { name: 'Timeline with team', idea: 'Version 5 for the helpers, and below it everyone else who works for you: the agent team, a workflow run and background tasks.', good_for: 'One place that shows who is working, on what, and for how much.', gives_up: 'The chart is two rows lower. A team of more than five shows the five that cost most, then "and 3 more".', empty: 'A group without entries is left out; without a team the page looks like version 5.', rows: [
  ...prose(`*One helper failed in turn ${failed.turn}; the tests passed in turn ${passTurn}*`),
  [seg('What each turn cost. ', 'dim'), seg('██', 'r3'), seg(' a helper ', 'dim'), seg('██', 'act'), seg(' a helper that failed', 'dim')],
  _,
  ...bricks(costs.map((c, i) => { const u = Math.max(...costs) / 12, a = A.rows.find(r => r.turn === i + 1), n = Math.round(c / u), k = a ? Math.max(1, Math.round(a.usd / u)) : 0; return stack([k, a === failed ? 'act' : 'r3'], [n - k, 'track']) }), 6),
  axis(A.rows.map(r => r.turn)),
  ...leads([done, failed, running].map(r => ({ turn: r.turn, mark: M[r.state], title: r.name + (r === running ? ', still running' : r === failed ? ' failed' : ''), sub: `${r.time}, ${usd(r.usd)}${r === running ? ' so far' : ''}` }))),
  _,
  lr([seg('Team', 'ink b'), seg('  3 teammates, 2 working', 'dim')], [seg(usd(sum(TEAM.map(t => t[6]))), 'ink b')]),
  ...TEAM.map(([g, st, n, model, state, ctx, c]) => [seg(g + ' ', st), seg(padR(n, 10)), seg(padR(model, 12), 'dim'), seg(padR(state, 11)), seg(padL(ctx, 5)), seg(' in context', 'dim'), seg(padL(usd(c), 9))]),
  _,
  lr([seg('Workflow', 'ink b'), seg('  build ticket, step 2 of 4', 'dim')], [seg('$1.20', 'ink b')]),
  lr([seg('Background', 'ink b'), seg('  npm run dev', 'dim')], [seg('41 minutes', 'dim')]),
  _,
  [...need, sp(3), ...keys(['m', 'Put /mcp in the box'])],
] }
