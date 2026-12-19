import { S, _, seg, sp, lr, padL, usd, hbar, columns, ramp, prose, indent, next, keys, btn, ACT, MARK, calmRow, calmHead, RULE, ledHead, ledRow, sheet, TURNS, axis, leads } from '../kit.mjs'
const { session: s, context: c, cache, limits: lim, nudge, tools, agents, files, rework } = S
const cost = S.turn_cost_usd, ctx = S.context_k_per_turn
const times = Math.round(s.last_turn_usd / s.first_turn_usd), toAuto = c.turns_until_autocompact
const running = agents.rows.filter(a => a.state === 'running').length
const ago = rework.last_check.match(/\d+m/)[0]
const GO = [['c', 'Coach'], ['t', 'Tools'], ['g', 'Agents'], ['f', 'Files'], ['e', 'Events']].flatMap(([a, b], i) => [...(i ? [sp(1)] : []), ...btn(a, b)])

// ================================================================ 1 Calm rows
const calm = [
  calmHead(MARK.look, nudge.title),
  ...indent(prose(`The last turn cost ${times}× the first. A fresh start saves ${nudge.saving}.`, 56)).map(r => r.map(([t]) => [t, 'dim'])),
  _,
  [sp(2), ...ACT],
  _, _,
  calmRow('Context', c.pct + '% full', c.pct / 100, 'getting heavy', { mark: MARK.look, hot: true }),
  _,
  calmRow('5-hour limit', lim.five_hour_pct + '% used', lim.five_hour_pct / 100, 'resets in ' + lim.five_hour_resets),
  _,
  calmRow('Week limit', lim.week_pct + '% used', lim.week_pct / 100, 'resets in ' + lim.week_resets),
  _,
  calmRow('Cache', '', null, 'warm for ' + cache.warm_left),
  _,
  calmRow('Spent', usd(s.spent_usd), null, `last turn ${usd(s.last_turn_usd)}`),
  _,
  calmRow('Tool calls', String(tools.total), null, `${tools.failed} failed`),
  _,
  calmRow('Untested edits', String(rework.edits_since_check), null, `last test ${ago} ago`),
  _, _,
  [sp(2), ...GO],
]

// ================================================================ 2 Warm hero
// Two columns a turn: 14 turns behind you, then the turns until Claude Code shortens the chat.
const hero = (() => {
  const H = 12, all = [...ctx, ...Array.from({ length: toAuto }, (_, i) => c.used_k + (c.autocompact_k - c.used_k) * (i + 1) / toAuto)]
  const sh = sheet(H + 3), now = TURNS * 2, W = all.length * 2
  sh.paste(0, 0, columns(all, H, 2, 0, i => i < TURNS ? ramp(all[i] / c.autocompact_k) : 'track', c.autocompact_k))
  sh.big(0, 0, c.pct + '%')
  sh.put(5, 0, 'of the context is full')
  sh.put(H, 0, 'turn 1', 'dim'); sh.right(H, now, `now`, 'ink b')
  sh.right(H, W, `about ${toAuto} turns`, 'dim'); sh.right(H + 1, W, 'until Claude shortens the chat', 'dim')
  const facts = sheet(2); [[usd(s.spent_usd), 'spent so far'], [usd(s.last_turn_usd), `last turn, ${times}× the first`], [cache.reused_pct + '%', 'reused from cache']].forEach(([v, w], i) => { const x = [0, 16, 42][i]; facts.put(0, x, v, 'ink b'); facts.put(1, x, w, 'dim') })
  return [...sh.rows(), ...facts.rows(), _, _,
    [seg('◆ ', 'watch b'), seg(nudge.title, 'ink b'), seg(`, saves ${nudge.saving}`, 'dim')],
    _, ACT, _, GO]
})()

// ================================================================ 3 Plain words
const failed = agents.rows.find(a => a.state === 'failed')
const plain = [
  ...prose('*The work is going fine, but it is getting expensive.*'),
  _,
  ...prose(`The conversation has grown to *${c.used_k}k tokens*, ${c.pct}% of what fits. Claude re-reads all of it on every call, so the last turn cost *${usd(s.last_turn_usd)}*, ${times} times as much as the first.`),
  _,
  ...prose(`So far you have spent *${usd(s.spent_usd)}* in ${s.duration.replace('m', '')} minutes. You have used ${lim.five_hour_pct}% of your 5-hour limit, and it resets in ${lim.five_hour_resets.replace(' ', '\u00a0')}. A pause of up to ${cache.warm_left} costs nothing extra.`),
  _,
  ...prose(`Two things can wait. ${rework.edits_since_check} edits have not been tested yet, and git push needs your approval. One helper is still running.`),
  _, _,
  ...next(`when this task is done, ask for a hand-off note, then type */clear*. That saves *${nudge.saving}*.`),
  _,
  ACT,
  _, _,
  GO,
]

// ================================================================ 4 Ledger
const part = c.parts_k
const ledger = [
  lr([seg('◆ ', 'watch b'), seg(nudge.title, 'ink b')], [seg(`saves ≈${nudge.saving.replace('about ', '')}`, 'dim')]),
  _,
  [sp(2), ...ACT],
  _,
  ledHead('What', 'Now', 'Share', 'Note'),
  RULE,
  ledRow('Context', c.used_k + 'k', c.used_k / c.window_k, 'getting heavy', { hot: true }),
  ledRow('  Conversation', part.conversation + 'k', part.conversation / c.window_k),
  ledRow('  System and tools', part['system + tools'] + 'k', part['system + tools'] / c.window_k),
  _,
  ledRow('Spent', usd(s.spent_usd), null, 'in ' + s.duration),
  ledRow('  Last turn', usd(s.last_turn_usd), null, `${times}× the first`),
  ledRow('  Typical turn', usd(s.typical_turn_usd), null),
  ledRow('  Helpers', usd(agents.cost_usd), agents.cost_usd / s.spent_usd, `${running} running`),
  _,
  ledRow('5-hour limit', lim.five_hour_pct + '%', lim.five_hour_pct / 100, 'resets in ' + lim.five_hour_resets, { share: false }),
  ledRow('Week limit', lim.week_pct + '%', lim.week_pct / 100, 'resets in ' + lim.week_resets, { share: false }),
  _,
  ledRow('Cache time left', cache.warm_left, parseInt(cache.warm_left) / 60, 'of ' + cache.ttl),
  ledRow('Cache reused', cache.reused_pct + '%', cache.reused_pct / 100, `1 rebuild, ${usd(cache.rebuilds[0].usd)}`, { share: false }),
  _,
  ledRow('Tool calls', String(tools.total), null, `${tools.failed} failed`),
  ledRow('Files edited', String(files.edited), files.edited / files.touched, `of ${files.touched} opened`),
  ledRow('Untested edits', String(rework.edits_since_check), null, `last test ${ago} ago`),
  _,
  [sp(2), ...GO],
]

// ================================================================ 5 Timeline
const marks = [
  { turn: cache.rebuilds[0].turn, mark: ['◆', 'dim'], title: 'Cache rebuilt', sub: `after a model switch, ${usd(cache.rebuilds[0].usd)}` },
  { turn: tools.failed_in_turns[0], mark: ['✗', 'dim b'], title: 'Tests failed', sub: 'a slow command held it up for 2:40' },
  { turn: tools.failed_in_turns[1], mark: MARK.bad, title: 'git push denied', sub: 'needs your approval', open: true },
  { turn: TURNS, mark: MARK.look, title: 'Most expensive turn', sub: `${usd(s.last_turn_usd)}, ${times}× the first` },
]
const timeline = [
  [seg('Turns are getting expensive', 'ink b')],
  [seg(`Cost per turn, ${usd(s.spent_usd)} so far`, 'dim')],
  _,
  ...columns(cost, 8, 3, 1, i => ramp(cost[i] / s.last_turn_usd)).map((r, i) => i ? r : [...r, sp(1)]),
  axis(marks.map(m => m.turn)),
  ...leads(marks),
  _,
  ...next(`start fresh after this task. That saves ${nudge.saving}.`, 60),
  _,
  ACT,
  _,
  GO,
]

export default [
  { name: 'Calm rows', idea: 'One step at the top, then one quiet line per topic; colour appears only where something needs attention.', good_for: 'A glance while you work: if nothing is coloured, nothing needs you.', gives_up: 'How things changed over time; you only see where they stand now.', empty: 'Before the first turn the top line says "Nothing to do yet" and every row shows a dash without a bar.', rows: calm },
  { name: 'Warm hero', idea: 'One hill: the colour is the context you have filled, the grey is the room that is left.', good_for: 'Seeing in a second how full the session is, and how soon it will matter.', gives_up: 'Tools, helpers and files; you reach them through the keys.', empty: 'A flat grey line with "The hill starts with your first turn" in the sky above it.', rows: hero },
  { name: 'Plain words', idea: 'A short note from a colleague: how it goes, what it costs, what can wait, and what to do next.', good_for: 'Anyone who does not want to learn what the numbers mean.', gives_up: 'Quick scanning: you have to read it, and nothing shows a trend.', empty: 'One sentence: "Nothing has happened yet; send your first message and this note will fill in."', rows: plain },
  { name: 'Ledger', idea: 'Every number in one table: the value, its share as a bar, and a short note, always in the same columns.', good_for: 'People who want all of it at once and know where to look.', gives_up: 'A clear first impression; the eye has to pick its own row.', empty: 'The same table with a dash for each value, so the rows never move once numbers arrive.', rows: ledger },
  { name: 'Timeline', idea: 'Your turns from left to right, what each one cost, and a line down to the ones where something happened.', good_for: 'Understanding when a session turned expensive or went wrong.', gives_up: 'Context, limits and cache, which the other versions show.', empty: 'The axis with no columns and the words "Your first turn will appear here".', rows: timeline },
]
