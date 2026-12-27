import { S, _, seg, sp, lr, padL, padR, usd, sum, columns, prose, indent, next, keys, P, SNOOZE, MARK, calmRow, calmHead, calmCols, RULE, cellbar, sheet, TURNS, X, axis } from '../kit.mjs'
// ---- what the sample says, and what follows from it
const cost = S.turn_cost_usd, ctx = S.context_k_per_turn, first = cost[0], last = cost.at(-1), times = Math.round(last / first)
const save = +S.nudge.saving.match(/\$([\d.]+)/)[1], fresh = last - save, K = S.context.used_k
const LIMIT = +S.nudge.evidence[0].match(/above (\d+)k/)[1], since = ctx.findIndex(k => k > LIMIT) + 1
const tips = S.advisor.rows.length, checks = S.advisor.rules_checked, H = S.advisor.history
const edits = S.rework.edits_since_check, allEdits = sum(S.files.rows.map(f => f.edits)), ago = S.rework.last_check.match(/(\d+m) ago/)[1]
const [, waited] = S.advisor.rows[2].title.match(/(\d+:\d+)/), waitTurn = +S.advisor.rows[2].title.match(/turn (\d+)/)[1]
const turnTook = S.events.rows.find(e => e[1] === 'turn ' + waitTurn && e[2].startsWith('done'))[2].match(/(\d+:\d+)/)[1]
const passedIn = 12
const T2 = 'Run the tests', T3 = 'Run slow commands in the background'
const go = keys(P, SNOOZE), CLEAR = 'ask for a hand-off note, then type */clear*.'

// ---- 1 Calm rows
const calm = [
  calmHead(MARK.look, S.nudge.title, `saves ≈${usd(save)} per turn`),
  ...indent(next(CLEAR, 56)),
  _,
  [sp(2), ...go],
  _, _,
  calmRow('Last turn', usd(last), 1, `${times}× the first`, { mark: MARK.look, hot: true }),
  _,
  calmRow('After /clear', '≈' + usd(fresh), fresh / last, 'per turn'),
  _, _,
  lr([sp(2), seg(T2, 'ink b')], [seg('less rework', 'dim')]),
  [sp(2), seg(`${edits} edits since they last passed, ${ago} ago.`, 'dim')],
  _,
  lr([sp(2), seg(T3, 'ink b')], [seg(`${waited} lost in turn ${waitTurn}`, 'dim')]),
  [sp(2), seg('Claude stood still until one command finished.', 'dim')],
  _, _,
  [sp(2), seg(`You followed ${H.followed} of ${H.shown} earlier tips.`, 'dim')],
]

// ---- 2 Warm hero: two thick bars, what a turn costs now and after the tip
const hero = (() => {
  const s = sheet(6); s.put(0, 0, 'about', 'dim'); s.big(1, 0, usd(save)); s.put(4, 37, 'less per turn', 'ink b'); s.put(5, 37, 'if you start fresh', 'dim')
  const now = [seg('█'.repeat(60), 'r6')], n = Math.round(fresh / last * 60)
  const after = t => [seg('█'.repeat(n), 'accent'), seg(padR(t, 60 - n), 'dim bg:track')]
  return [...s.rows(), _, _,
    lr([seg('Your last turn', 'ink b')], [seg(usd(last), 'ink b')]), now, now, now, _,
    lr([seg('A turn after /clear', 'ink b')], [seg('≈' + usd(fresh), 'ink b')]), after(''), after(`  ≈${usd(save)} saved`), after(''), _, _,
    [seg('◆ ', 'watch b'), seg(S.nudge.title, 'ink b')],
    ...next(CLEAR), _, go, _,
    [seg('Later: run the tests, and look at a slow command.', 'dim')]]
})()

// ---- 3 Plain words
const word = n => ['no', 'one', 'two', 'three', 'four', 'five'][n]
const plain = [
  ...prose(`*I have ${word(tips)} tips for you. The first matters most.*`),
  _,
  ...prose(`*Start fresh once this task is done.* Claude re-reads ${K}k tokens on every call, so your last turn cost ${usd(last)} and your first only ${usd(first)}. A fresh start saves *about ${usd(save)} per turn*.`),
  _,
  ...prose(`*Run the tests before you go on.* There are ${word(edits)} edits since they last passed, ${parseInt(ago)} minutes ago. A mistake found now is cheap to fix.`),
  _,
  ...prose(`*Let slow commands run in the background.* One of them held up turn ${waitTurn} for ${waited}, and Claude could have kept working.`),
  _, _,
  ...next('when this task is done, ask for a hand-off note, then type */clear*.'),
  _,
  go,
  _,
  [seg(`You followed ${word(H.followed)} of my last ${word(H.shown)} tips.`, 'dim')],
]

// ---- 4 Ledger
const tip = (name, when, saves, hot) => [hot ? seg('◆ ', 'watch b') : sp(2), seg(padR(name, 36), hot ? 'ink b' : 'ink'), seg(padR(when, 6), 'dim'), seg(padL(saves, 16), hot ? 'ink b' : 'ink')]
const why = (name, val, of, hot) => [hot ? seg('◆ ', 'watch b') : sp(2), seg(padR(name, 24), hot ? 'ink b' : 'ink'), seg(padL(val, 7), hot ? 'watch b' : 'ink'), sp(3), seg(of, 'dim')]
const ledger = [
  [sp(2), seg(padR('Tip', 36) + padR('When', 6) + padL('Saves', 16), 'dim')],
  RULE,
  tip(S.nudge.title, 'Next', `≈${usd(save)} per turn`, true),
  tip(T2, 'Later', 'less rework'),
  tip('Run slow commands in background', 'Later', `${waited} in turn ${waitTurn}`),
  _,
  [sp(2), ...go],
  _, _,
  [sp(2), seg(padR('Why', 24) + padL('Now', 7) + '   Compared with', 'dim')],
  RULE,
  why('Context', K + 'k', `a tip starts at ${LIMIT}k`, true),
  why('Last turn', usd(last), `${usd(first)} for the first turn`),
  why('A turn after /clear', '≈' + usd(fresh), `${usd(last)} for the last turn`),
  why('Edits not tested', String(edits), `${allEdits} edits in all`),
  why('Waiting on a command', waited, `${turnTook} for all of turn ${waitTurn}`),
  _, _,
  [sp(2), seg(padR('Earlier tips', 24) + padL('Count', 7) + `   Share of ${H.shown}`, 'dim')],
  RULE,
  ...[['Followed', H.followed], ['Snoozed', H.snoozed], ['Ran out', H.expired]].map(([l, n]) => [sp(2), seg(padR(l, 24)), seg(padL(String(n), 7)), sp(3), ...cellbar(n / H.shown, 10)]),
  _,
  [sp(2), seg(`${checks} checks run, ${tips} found something.`, 'dim')],
]

// ---- 5 Timeline: a lane for each tip, on the turns where its cause happened
const timeline = (() => {
  const lane = (marks, ...words) => { const s = sheet(1)
    for (let t = 1; t <= TURNS; t++) { const m = marks[t]; m ? s.put(0, X(t) - 1, m === '✓' ? ' ✓' : '▆'.repeat(marks[t + 1] === m ? 4 : 3), m === '✓' ? 'good b' : m) : s.put(0, X(t) - 1, '┈┈┈', 'rule') }
    return s.rows() }
  const span = (a, b, st) => Object.fromEntries(Array.from({ length: b - a + 1 }, (__, i) => [a + i, st]))
  const block = (name, right, marks, hot) => [lr([...(hot ? [seg('◆ ', 'watch b')] : [sp(2)]), seg(name, hot ? 'ink b' : 'ink')], [seg(right, 'dim')], 60), ...lane(marks)]
  return [
    [seg(S.nudge.title, 'ink b')],
    [seg(`Turns got expensive when the context passed ${LIMIT}k.`, 'dim')],
    _,
    ...(() => { const s = sheet(3); s.paste(0, 0, columns(cost, 3, 3, 1, i => i + 1 >= since ? 'r5' : 'r2')); s.put(2, 56, 'cost', 'dim'); return s.rows() })(),
    axis([waitTurn, since, TURNS]),
    _, _,
    ...block(S.nudge.title, `since turn ${since}`, span(since, TURNS, 'r5'), true),
    _, _,
    ...block(T2, `passed in turn ${passedIn}, ${edits} edits since`, { [passedIn]: '✓', ...span(passedIn + 1, TURNS, 'dim') }),
    _, _,
    ...block(T3, `${waited} lost in turn ${waitTurn}`, { [waitTurn]: 'dim' }),
    _, _,
    ...next(CLEAR),
    _,
    go,
  ]
})()

export default [
  { name: 'Calm rows', idea: 'Three ranked tips, and only the first one opens up to show its evidence.', good_for: 'Seeing in two seconds which tip matters and why.', gives_up: 'The evidence for tips two and three is one short line each.', empty: 'One line says that all 36 checks are quiet, with the earlier tips below it.', rows: calm },
  { name: 'Warm hero', idea: 'Two thick bars: what a turn costs now, and what it would cost after the first tip.', good_for: 'Feeling what the top tip is worth without reading.', gives_up: 'The other tips shrink to one line, and it needs a tip with a dollar saving.', empty: 'Only the bar of the last turn stays, with "Nothing to save right now" above it.', rows: hero },
  { name: 'Plain words', idea: 'A short note that gives the tips in order, each with its reason.', good_for: 'People who want to be told what to do, not to read a chart.', gives_up: 'You cannot compare numbers at a glance.', empty: 'The note says "I have no tips for you now, carry on."', rows: plain },
  { name: 'Ledger', idea: 'One table each for tips, reasons and earlier tips, every number next to what it is compared with.', good_for: 'Checking the evidence behind every tip at once.', gives_up: 'It takes a moment to read.', empty: 'The tip rows give way to one line, "36 checks run, none found anything", and the earlier tips stay.', rows: ledger },
  { name: 'Timeline', idea: 'Every tip has its own lane, marked on the turns where its cause happened.', good_for: 'Seeing when things went wrong and whether they still do.', gives_up: 'Savings are left out, so the order alone says what matters most.', empty: 'The small cost chart stays, and one line says that no turn needs a tip.', rows: timeline },
]
