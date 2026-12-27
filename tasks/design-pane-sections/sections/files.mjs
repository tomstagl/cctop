import { S, _, seg, sp, len, padL, padR, sum, ramp, prose, indent, next, keys, P, MARK, calmRow, calmHead, calmCols, RULE, cellbar, sheet, TURNS, X, axis, bricks, stack, leads } from '../kit.mjs'
const F = S.files.rows.map(f => ({ ...f, added: f.added ?? 0, removed: f.removed ?? 0 })), all = k => sum(F.map(f => f[k]))
const lines = f => f.added + f.removed
const changed = F.filter(f => f.edits).sort((a, b) => lines(b) - lines(a)), onlyRead = F.filter(f => !f.edits).sort((a, b) => b.reads - a.reads)
const byReads = [...F].sort((a, b) => b.reads - a.reads), again = byReads.filter(f => f.reads >= 3), top = byReads[0]
const reads = all('reads'), repeats = reads - F.length, untested = S.rework.edits_since_check
const topBig = S.tools.largest_results.find(r => r.what === top.path)
const minus = n => '−' + n, base = p => p.slice(p.lastIndexOf('/') + 1), dir = p => p.slice(0, p.lastIndexOf('/') + 1)
const NEXT = 'ask Claude to read only the lines it needs.', go = keys(P)

// ---- 1 Calm rows
const calm = [
  calmHead(MARK.look, `${top.path} was read ${top.reads} times`),
  [sp(2), seg(`One read alone took ${topBig.k}k tokens, in turn ${topBig.turn}.`, 'dim')],
  ...indent(next(NEXT, 56)),
  _,
  [sp(2), ...go],
  _, _,
  calmCols('Read most often', 'Reads'),
  ...again.map(f => calmRow(f.path, String(f.reads), f.reads / top.reads, f === top ? `${topBig.k}k in one read` : f.edits ? '' : 'never changed', f === top ? { mark: MARK.look, hot: true } : {})),
  [sp(2), seg(`${F.length - again.length} more files, read once or twice`, 'dim')],
  _, _,
  calmCols('Changed most', 'Lines', 'Added, removed'),
  ...changed.map(f => calmRow(f.path, String(lines(f)), lines(f) / lines(changed[0]), '+' + f.added + (f.removed ? '  ' + minus(f.removed) : ''))),
  _, _,
  [sp(2), seg(`${untested} edits are not tested yet`)],
]

// ---- 2 Warm hero: one brick per read, the first is sand, every repeat is warmer
const hero = (() => {
  const cols = byReads.filter(f => f.reads > 1), w = 7, H = top.reads * 2, once = F.filter(f => f.reads === 1).length, s = sheet(H + 3)
  cols.forEach((f, i) => { const x = i * (w + 1)
    for (let k = 0; k < f.reads; k++) { const st = 'r' + (k + 1), y = H - 1 - 2 * k; s.put(y, x, '█'.repeat(w), st); s.put(y - 1, x, '▄'.repeat(w), st) }
    s.put(H, x, f.reads + '×', 'ink b'); s.put(H + 1, x, base(f.path).replace(/\.\w+$/, '')); s.put(H + 2, x, dir(f.path), 'dim') })
  s.big(0, 20, String(repeats)); s.put(3, 37, `of ${reads} reads`, 'ink b'); s.put(4, 37, 'were repeats', 'ink b')
  return [...s.rows(), _,
    [seg(`One brick is one read. ${once} more files were read once.`, 'dim')], _, _,
    [seg('◆ ', 'watch b'), seg(`${top.path} was read ${top.reads} times`, 'ink b')],
    ...next(NEXT), _, go]
})()

// ---- 3 Plain words
const [x, y, z] = [...changed].sort((a, b) => b.added - a.added), never = again.filter(f => !f.edits)
const plain = [
  ...prose(`*Claude changed ${changed.length} files and looked at ${onlyRead.length} others.*`),
  _,
  ...prose(`Most of the work went into *${x.path}*: ${x.added} lines added, ${x.removed} removed. After that came *${y.path}* with ${y.added} new lines and *${z.path}* with ${z.added}.`),
  _,
  ...prose(`One thing stands out. Claude read *${top.path}* *${top.reads}\u00a0times*. One of those reads, in turn ${topBig.turn}, took ${topBig.k}k tokens, and those ${topBig.k}k tokens are sent again with every call.`),
  _,
  ...prose(`*${never[0].path}* and *${never[1].path}* were read ${never[0].reads} times each and never changed.`),
  _,
  ...prose(`The last ${untested} edits have not been tested yet.`),
  _, _,
  ...next('run the tests. After that, ask Claude to read only the lines it needs.'),
  _,
  go,
]

// ---- 4 Ledger
const maxE = Math.max(...F.map(f => f.edits)), maxL = Math.max(...F.map(lines))
const row = f => { const hot = f === top, st = hot ? 'ink b' : 'ink'
  return [hot ? seg('◆ ', 'watch b') : sp(2), seg(padR(f.path, 16), st), seg(padL(String(f.reads), 2), hot ? 'watch b' : 'ink'), sp(1), ...cellbar(f.reads / top.reads, 6, hot ? 'r4' : 'dim'), sp(2),
    ...(f.edits ? [seg(padL(String(f.edits), 2)), sp(1), ...cellbar(f.edits / maxE, 6), seg(padL('+' + f.added, 6)), seg(padL(f.removed ? minus(f.removed) : '·', 8), 'dim'), sp(1), ...cellbar(lines(f) / maxL, 7)] : [seg(' ·', 'dim')])] }
const ledger = [
  [sp(2), seg(padR('Changed', 16) + padR('Reads', 11) + padR('Edits', 9) + padL('Added', 6) + padL('Removed', 8) + ' Lines', 'dim')],
  RULE,
  ...changed.map(row),
  _, _,
  [sp(2), seg(padR('Only read', 16) + padR('Reads', 11), 'dim')],
  RULE,
  ...onlyRead.map(row),
  _,
  [sp(2), seg(padR(`All ${F.length}`, 16) + padL(String(reads), 2) + ' '.repeat(9) + padL(String(all('edits')), 2) + ' '.repeat(7) + padL('+' + all('added'), 6) + padL(minus(all('removed')), 8), 'ink b')],
  _, _,
  [seg('◆ ', 'watch b'), seg(`${top.path}: one read alone took ${topBig.k}k tokens`)],
  ...indent(next(NEXT, 56)),
  _,
  [sp(2), ...go],
]

// ---- 5 Timeline: reads grow up, edits grow down, one row each
const timeline = (() => {
  const turns = Array.from({ length: TURNS }, (__, i) => i + 1), n = (f, k, t) => f[k].filter(v => v === t).length
  const col = (k, t) => { const mine = n(top, k, t), rest = sum(F.map(f => n(f, k, t))) - mine; return stack([mine, 'r5'], [rest, 'r2']) }
  const up = Math.max(...turns.map(t => col('read_in', t).length)), down = Math.max(...turns.map(t => col('edited_in', t).length)), s = sheet(up + 1 + down)
  const brick = (r, t, st) => s.put(r, X(t) - 1, '▆▆▆', st)
  for (const t of turns) { col('read_in', t).forEach((st, i) => brick(up - 1 - i, t, st)); col('edited_in', t).forEach((st, i) => brick(up + 1 + i, t, st)) }
  s.paste(up, 0, [axis([topBig.turn, 12, TURNS])])
  s.put(up - 1, 56, 'read', 'dim'); s.put(up + 1, 56, 'edit', 'dim')
  // the lines start under the axis, so they pass the empty part of the lower half
  const L = leads([
    { turn: topBig.turn, mark: ['◆', 'watch b'], title: `${top.path} read`, sub: `${topBig.k}k tokens in one go` },
    { turn: 12, mark: MARK.ok, title: 'Tests passed', sub: 'after they failed in turn 11' },
    { turn: TURNS, mark: ['●', 'dim'], title: `${top.path} edited again`, sub: `${untested} edits since the last test` }], 1)
  return [
    ...prose(`*${top.path}: ${topBig.k}k read in turn ${topBig.turn}, edited again in turn ${TURNS}*`),
    [seg('One brick is one read or one edit. ', 'dim'), seg('▆▆', 'r5'), seg(` ${top.path}`, 'dim')],
    _,
    ...s.rows(),
    ...L,
    _,
    ...next(NEXT),
    _,
    go,
  ]
})()

export default [
  { name: 'Calm rows', idea: 'What was read too often, then what changed, with one solid bar each.', good_for: 'A quick look between two messages.', gives_up: 'Files read once or twice are only counted, not named.', empty: 'One quiet line: Claude has not opened a file yet.', rows: calm },
  { name: 'Warm hero', idea: 'Every read is a brick, so a file that is read too often becomes a warm tower.', good_for: 'Seeing at a glance whether Claude keeps going back to the same file.', gives_up: 'Lines added and removed are not shown.', empty: 'A flat sand-coloured ground line and the words: no file was read twice.', rows: hero },
  { name: 'Plain words', idea: 'A short note that says what changed, what stands out and what to do.', good_for: 'People who do not want to read a table.', gives_up: 'You cannot compare files with each other.', empty: 'One sentence: Claude has not opened a file yet, so there is nothing to report.', rows: plain },
  { name: 'Ledger', idea: 'Every file with its reads, edits and lines in one aligned table.', good_for: 'Checking one particular file, or the totals.', gives_up: 'Nothing tells you when it happened.', empty: 'The table head, and below it: no files yet.', rows: ledger },
  { name: 'Timeline', idea: 'Reads above the turn numbers and edits below them, with the most-read file in a stronger colour.', good_for: 'Seeing when Claude was looking around, when it was changing things, and where one file kept coming back.', gives_up: 'Only one file is named in the chart; the others are in the Ledger.', empty: 'The empty turn axis, and below it: no file was opened so far.', rows: timeline },
]
