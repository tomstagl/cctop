import { S, _, seg, sp, lr, padL, padR, len, usd, columns, ramp, prose, indent, next, keys, P, ACT, card, MARK, calmRow, calmHead, RULE, ledHead, ledRow, sheet, TURNS, X, axis } from '../kit.mjs'
const { nudge: N, context: C, cache: K, limits: L, rework: R, queue: Q } = S
const cost = S.turn_cost_usd, ctx = S.context_k_per_turn
const first = cost[0], last = cost.at(-1), times = Math.round(last / first)
const save = Number(N.saving.match(/[\d.]+/)[0]), fresh = last - save
const LIMIT = 300                                   // the line the tip's evidence names
const warm = parseInt(K.warm_left) / 60             // of the 1h the cache lives
const ago = R.last_check.match(/\d+m/)[0], blocked = Q[1].title.match(/\d+:\d+/)[0]
const rebuilt = K.rebuilds[0]

// ---------------------------------------------------------------- 1 Calm rows
const pair = (label, value) => [sp(2), seg(padR(label, 9), 'dim'), seg(value)]
const calm = [
  calmHead(MARK.look, N.title),
  ...indent(prose(N.why, 56)).map(r => r.map(([t]) => [t, 'dim'])),
  _,
  ...prose(N.fix_prompt, 48).map((r, i) => [sp(2), seg(padR(i ? '' : 'Ask for', 9), 'dim'), ...r]),
  pair('Then', N.then),
  pair('Saves', N.saving),
  _,
  [sp(2), ...ACT],
  _, _,
  calmRow('Context', C.pct + '% full', C.pct / 100, 'getting heavy', { mark: MARK.look, hot: true }),
  _,
  calmRow('5-hour limit', L.five_hour_pct + '% used', L.five_hour_pct / 100, 'resets in ' + L.five_hour_resets),
  _,
  calmRow('Cache', '', null, `warm for ${K.warm_left}`),
  _,
  calmRow('Untested edits', String(R.edits_since_check), null, `last test ${ago} ago`),
  _, _,
  pair('Later', 'Run the tests'),
  pair('', `Look at the command that held up turn 11 for ${blocked}`),
]

// ---------------------------------------------------------------- 2 Warm hero
const hero = (() => {
  const H = 13, s = sheet(H + 2), W = 3, x2 = 51
  s.paste(0, 0, columns(cost, H, W, 0, i => ramp((cost[i] - first * .6) / (last - first * .6)), last))
  s.paste(0, x2, columns([fresh], H, 6, 0, () => 'accent', last))
  s.big(0, 0, times + '×')
  s.put(3, 17, 'the cost')
  s.put(4, 17, 'of turn 1')
  s.put(H - 7, 46, 'about', 'dim')
  s.put(H - 6, 46, `${usd(save)} less`, 'ink b')
  s.put(H - 5, 46, 'per turn', 'dim')
  s.put(H, 0, usd(first)); s.right(H, TURNS * W, usd(last), 'ink b'); s.put(H, x2, '≈' + usd(fresh), 'ink b')
  s.put(H + 1, 0, 'turn 1', 'dim'); s.right(H + 1, TURNS * W, `turn ${TURNS}`, 'dim'); s.put(H + 1, 46, 'after /clear', 'dim')
  // The tip sits on the prompt it belongs to, as a filled band two rows high: the one thing to act on.
  const band = [[seg('▄'.repeat(60), 'watch')], [seg(padR(`  ${N.title}`, 60), 'oninv bg:watch b')], [seg('▀'.repeat(60), 'watch')]]
  return [...s.rows(), _, ...band, ...card(), _, ACT]
})()

// ---------------------------------------------------------------- 3 Plain words
const words = [
  ...prose('*This session has grown heavy.*'),
  _,
  ...prose(`Claude re-reads *${C.used_k}k tokens* on every call. Your last turn cost *${usd(last)}*, the first one ${usd(first)}. A fresh start would save *about ${usd(save)} per turn*.`),
  _,
  ...prose(`There is no rush, so finish this task first. Claude Code would shorten the chat by itself in about ${C.turns_until_autocompact} turns. Until then, a pause of up to ${K.warm_left} costs nothing extra.`),
  _,
  ...prose(`Your last ${R.edits_since_check} edits still need a test run.`),
  _, _,
  ...next('when this task is done, ask Claude for this note, then type */clear* and start with it.'),
  _,
  ...card().slice(0, -1),
  _,
  ACT,
]

// ---------------------------------------------------------------- 4 Ledger
const tip = (name, when, saves, hot) => [hot ? seg('◆ ', 'watch b') : sp(2), seg(padR(name, 34), hot ? 'ink b' : 'ink'), seg(padR(when, 8), 'dim'), seg(padL(saves, 16), hot ? 'ink b' : 'ink')]
const ledger = [
  [sp(2), seg(padR('Tip', 34) + padR('When', 8) + padL('Saves', 16), 'dim')],
  RULE,
  tip(N.title, 'Next', `≈${usd(save)} per turn`, true),
  tip('Run the tests', 'Later', 'less rework'),
  tip('Look at a slow command', 'Later', `${blocked} in turn 11`),
  _,
  ...indent(card()),
  _,
  [sp(2), ...ACT],
  _, _,
  ledHead('Check', 'Now', 'Share', 'Note'),
  RULE,
  ledRow('Context', C.used_k + 'k', C.pct / 100, 'getting heavy', { hot: true }),
  ledRow('Last turn', usd(last), null, `${times}× the first`),
  ledRow('Cache time left', K.warm_left, warm, `of ${K.ttl}`),
  ledRow('Cache reused', K.reused_pct + '%', K.reused_pct / 100, `1 rebuild, ${usd(rebuilt.usd)}`, { share: false }),
  ledRow('5-hour limit', L.five_hour_pct + '%', L.five_hour_pct / 100, 'resets in ' + L.five_hour_resets, { share: false }),
  ledRow('Week limit', L.week_pct + '%', L.week_pct / 100, 'resets in ' + L.week_resets, { share: false }),
  ledRow('Untested edits', String(R.edits_since_check), null, `last test ${ago} ago`),
  _,
  [sp(2), seg(`The chat gets shortened in about ${C.turns_until_autocompact} turns.`, 'dim')],
]

// ---------------------------------------------------------------- 5 Timeline
const timeline = (() => {
  const over = ctx.findIndex(v => v > LIMIT), H = 8, max = 400 * 1.03, s = sheet(H)
  const edge = H - 1 - Math.round(LIMIT / max * H)            // the 300k line sits just above this row's floor
  s.put(edge, 0, '▁'.repeat(55), 'rule')
  s.paste(0, 0, columns(ctx, H, 3, 1, i => i >= over ? 'r6' : 'r2', max).map(r => r))
  s.put(edge, 0, `${LIMIT}k `, 'dim')
  s.put(0, 56, `${C.used_k}k`, 'ink b')
  /** a lane: its name, a dotted line, and each mark with its words beside it */
  const lane = (label, ...items) => { const l = sheet(1, 60); l.put(0, 0, label, 'dim'); let at = len(label) + 1; const end = X(TURNS) + 2
    for (const [x, t, st] of items) { if (x - 1 > at) l.put(0, at, '┈'.repeat(x - 1 - at), 'rule'); l.put(0, x, t, st); at = x + len(t) + 1 }
    if (at < end) l.put(0, at, '┈'.repeat(end - at), 'rule'); return l.rows()[0] }
  return [
    [seg(N.title, 'ink b')],
    [seg(`The context passed ${LIMIT}k in turn ${over + 1}, and turns got expensive.`, 'dim')],
    _,
    ...s.rows(),
    axis([rebuilt.turn, 11, 12, TURNS]),
    [seg('Context after each turn', 'dim')],
    _,
    lane('Cache', [X(rebuilt.turn), '◆', 'ink'], [X(rebuilt.turn) + 2, `rebuilt after a model switch, ${usd(rebuilt.usd)}`]),
    _,
    lane('Tests', [X(11) - 7, 'failed'], [X(11), '✗', 'dim b'], [X(12), '✓', 'good b'], [X(12) + 2, `${R.edits_since_check} edits since`]),
    _,
    [seg('Now   ', 'dim'), seg(`${usd(last)} per turn, 5-hour limit ${L.five_hour_pct}%, cache warm for ${K.warm_left}`)],
    _,
    ...next('when this task is done, ask for a hand-off note, then type /clear.'),
    _,
    ACT,
  ]
})()

export default [
  { name: 'Calm rows', idea: 'One tip in plain rows, then four checks, each with a value and one short remark.', good_for: 'A quick glance while you work: only the amber row asks for attention.', gives_up: 'It does not show how the session got here.', empty: 'The top says "Nothing to do right now" and the four checks stay below it.', rows: calm },
  { name: 'Warm hero', idea: 'The cost of every turn climbs across the screen, and one blue block shows what a turn would cost after the tip.', good_for: 'Seeing in one second why the tip matters and what it gives you.', gives_up: 'Cache, limits and later tips are left out.', empty: 'The same hill of turns is drawn without the big number, with "Nothing to do right now" above it.', rows: hero },
  { name: 'Plain words', idea: 'A short note that says what is going on and what to do next.', good_for: 'People who do not want to learn what any number or bar means.', gives_up: 'You have to read it; you cannot check one value at a glance.', empty: 'The note is one sentence: "All is well, carry on."', rows: words },
  { name: 'Ledger', idea: 'All tips and all checks in two aligned tables, with solid bars inside the cells.', good_for: 'People who want every number the coach looks at in one place.', gives_up: 'It explains the least of the five.', empty: 'The tips table says "No tips" and the checks table stays.', rows: ledger },
  { name: 'Timeline', idea: 'The context grows turn by turn, and two lanes mark when the cache and the tests changed.', good_for: 'Understanding when the session got heavy, and why the tip comes now.', gives_up: 'Long sessions need old turns folded together, and limits get only a few words.', empty: 'The axis and lanes are drawn with no marks, and the last line says "Nothing to do right now".', rows: timeline },
]

// ---------------------------------------------------------------- the mix from the canvas comments:
// chart and band of 2, the sentences of 3, the Cache and Tests rows of 5, and an action on the untested edits
const mixed = (() => {
  const H = 9, W = 3, s = sheet(H + 2), x2 = 51, at = t => W * (t - 1) + 1
  s.paste(0, 0, columns(cost, H, W, 0, i => ramp((cost[i] - first * .6) / (last - first * .6)), last))
  s.paste(0, x2, columns([fresh], H, 6, 0, () => 'accent', last))
  s.big(0, 0, times + '×')
  s.put(2, 17, 'the cost'); s.put(3, 17, 'of turn 1')
  s.put(H - 6, 46, 'about', 'dim'); s.put(H - 5, 46, `${usd(save)} less`, 'ink b'); s.put(H - 4, 46, 'per turn', 'dim')
  s.put(H, 0, usd(first)); s.right(H, TURNS * W, usd(last), 'ink b'); s.put(H, x2, '≈' + usd(fresh), 'ink b')
  s.put(H + 1, 0, 'turn 1', 'dim'); s.right(H + 1, TURNS * W, `turn ${TURNS}`, 'dim'); s.put(H + 1, 46, 'after /clear', 'dim')
  const band = [[seg('▄'.repeat(60), 'watch')], [seg(padR(`  ${N.title}`, 60), 'oninv bg:watch b')], [seg('▀'.repeat(60), 'watch')]]
  const lane = (label, ...items) => { const l = sheet(1, 60); l.put(0, 0, label, 'dim'); let x0 = len(label) + 1
    for (const [x, t, st] of items) { if (x - 1 > x0) l.put(0, x0, '┈'.repeat(x - 1 - x0), 'rule'); l.put(0, x, t, st); x0 = x + len(t) + 1 } return l }
  const tests = lane('Tests', [at(11) - 7, 'failed'], [at(11), '✗', 'dim b'], [at(12), '✓', 'good b'], [at(12) + 2, `${ago} ago,`, 'dim'], [at(12) + 3 + len(`${ago} ago,`), `${R.edits_since_check} edits since`], [59, '›', 'accent b'])   // the whole row is pressable
  return [...s.rows(), _, ...band,
    ...prose(`Claude re-reads *${C.used_k}k tokens* on every call. Your last turn cost *${usd(last)}*, the first one ${usd(first)}. A fresh start would save *about ${usd(save)} per turn*.`),
    _, ...card(), _, ACT, _,
    lane('Cache', [at(rebuilt.turn), '◆', 'ink'], [at(rebuilt.turn) + 2, `rebuilt after a model switch, ${usd(rebuilt.usd)}`]).rows()[0],
    tests.rows()[0]]
})()
export const mix = { name: 'Your mix', idea: 'From your comments: the chart and band of version 2, the sentences of version 3, the Cache and Tests rows of version 5, and a Tests row you can press while edits are untested.', good_for: 'Seeing why, reading why, and acting, in that order.', gives_up: 'It is the fullest of the six; limits and later tips are left out.', empty: 'The chart stays, the band says "Nothing to do right now", and the Cache and Tests rows stay.', rows: mixed }
