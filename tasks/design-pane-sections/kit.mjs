import fs from 'fs'
// A row is an array of segments [text, style]. style = space-separated words: one ink, optional bg:<token>, b, u.
export const TOKENS = {
  dark:  { surface:'#17191c', ink:'#e8e5de', dim:'#a19d93', rule:'#4a4c50', track:'#33363b', accent:'#79b8d1', good:'#85c17e', watch:'#e3a83b', act:'#ec6a5e', oninv:'#17191c',
           r1:'#dccba6', r2:'#e0bf83', r3:'#e4b05c', r4:'#e79d48', r5:'#ea8a48', r6:'#ec774f', r7:'#e96457', r8:'#e04f52' },
  light: { surface:'#fbf9f4', ink:'#24221e', dim:'#676258', rule:'#c9c3b6', track:'#e3ddd0', accent:'#1c6a88', good:'#2c7438', watch:'#8f5a00', act:'#b5302a', oninv:'#fbf9f4',
           r1:'#a38650', r2:'#a67c36', r3:'#aa701c', r4:'#ad6210', r5:'#b15314', r6:'#b3441c', r7:'#b23625', r8:'#a82530' } }
const INKS = new Set([...Object.keys(TOKENS.dark)])
export const len = s => [...s].length
export const seg = (t, s='ink') => [t, s]
export const rowLen = r => r.reduce((n,[t])=>n+len(t),0)
/** left segments, right segments, filled with spaces to w (60) */
export const lr = (l, r=[], w=60) => [...l, [' '.repeat(Math.max(0, w-rowLen(l)-rowLen(r))), 'ink'], ...r]
export const padR = (t,w) => len(t)>w ? [...t].slice(0,w-1).join('')+'…' : t+' '.repeat(w-len(t))
export const padL = (t,w) => ' '.repeat(Math.max(0,w-len(t)))+t
const H=['','▏','▎','▍','▌','▋','▊','▉'], V=['','▁','▂','▃','▄','▅','▆','▇']
/** horizontal bar, eighth steps, returns segments of exactly `width` columns */
export function hbar(frac, width, style='r3', track='track') {
  const e=Math.round(Math.min(1,Math.max(0,frac))*width*8), full=Math.floor(e/8), part=H[e%8], rest=width-full-(part?1:0)
  return [['█'.repeat(full),style],...(part?[[part,style+' bg:'+track]]:[]),[' '.repeat(rest),'ink bg:'+track]].filter(([t])=>t) }
/** column chart, eighth steps. values -> array of `rows` rows (top first). styleOf(i) gives the ink per column */
export function columns(values, rows, colW=3, gap=1, styleOf=()=> 'r3', max=Math.max(...values)) {
  return Array.from({length:rows},(_,r)=>values.flatMap((v,i)=>{ const e=Math.max(v>0?1:0,Math.round(v/max*rows*8)), lvl=e-(rows-1-r)*8
    const ch=lvl>=8?'█':lvl>0?V[lvl]:' '; return [[ch.repeat(colW),styleOf(i)],...(i<values.length-1&&gap?[[' '.repeat(gap),'ink']]:[])] })) }
/** one-row sparkline */
export const spark = (values, styleOf=()=> 'r3', max=Math.max(...values)) => values.map((v,i)=>[['▁','▂','▃','▄','▅','▆','▇','█'][Math.min(7,Math.max(0,Math.ceil(v/max*8)-1))],styleOf(i)])
/** ramp token for 0..1 */
export const ramp = f => 'r'+Math.min(8,Math.max(1,Math.ceil(f*8)))
/** a pressable thing */
export const btn = (key,label) => [[` ${key} `,'oninv bg:dim b'],[` ${label} `,'ink bg:track']]
const OK = /^[\u0020-\u007e\u00a0-\u00ff…–—‘’“”•·›←↑→↓↳▸▾▴◂✓✗●○◐◆◇■□─━│┃┄┈╌┌┐└┘├┤┬┴┼╭╮╰╯╴╶╷╵╸╺▀▁▂▃▄▅▆▇█▉▊▋▌▍▎▏▐▔▕▖▗▘▙▚▛▜▝▞▟≈×−≥≤]*$/u
export function check(d, i) { const e=[]; for (const k of ['name','idea','good_for','gives_up','empty','rows']) if(!d[k]) e.push('missing '+k)
  if ((d.rows||[]).length>28) e.push(`${d.rows.length} rows, at most 28`)
  ;(d.rows||[]).forEach((r,n)=>{ const w=rowLen(r); if(w>60) e.push(`row ${n+1}: ${w} columns, at most 60`)
    for(const [t,s] of r){ if(!OK.test(t)) e.push(`row ${n+1}: character not allowed in "${t}"`); for(const p of (s||'ink').split(' ')) if(!(INKS.has(p)||['b','u'].includes(p)||(p.startsWith('bg:')&&INKS.has(p.slice(3))))) e.push(`row ${n+1}: unknown style "${p}"`) } })
  return e.map(x=>`design ${i+1} ${d.name||''}: ${x}`) }
const esc=s=>s.replace(/&/g,'&amp;').replace(/</g,'&lt;')
export const html = (rows) => rows.map(r=>'<div class=r>'+r.flatMap(([t,s])=>{ const p=(s||'ink').split(' '), ink=p.find(x=>INKS.has(x))||'ink', bg=p.find(x=>x.startsWith('bg:')); const st=`color:var(--${ink})${bg?`;background:var(--${bg.slice(3)})`:''}${p.includes('b')?';font-weight:700':''}${p.includes('u')?';text-decoration:underline':''}`
  if(/^[\x20-\x7e\u00a0-\u00ff]*$/.test(t)) return [`<span style="${st}">${esc(t)}</span>`]
  const I=`var(--${ink})`, B=bg?`var(--${bg.slice(3)})`:'transparent', box=(d,f)=>`<i style="background:linear-gradient(${d},${I} ${f}%,${B} ${f}%)"></i>`, Vb='▁▂▃▄▅▆▇█', Hb='▏▎▍▌▋▊▉'
  return [...t].map(c=>Vb.includes(c)?box('to top',(Vb.indexOf(c)+1)*12.5):Hb.includes(c)?box('to right',(Hb.indexOf(c)+1)*12.5):c==='▀'?box('to bottom',50):`<i style="${st}">${esc(c)}</i>`) }).join('')+'</div>').join('')
export const vars = m => Object.entries(TOKENS[m]).map(([k,v])=>`--${k}:${v}`).join(';')
export const CSS = `.t{font:15px/18px Menlo,"DejaVu Sans Mono",Consolas,monospace;background:var(--surface);color:var(--ink);padding:12px 12px;width:542px;box-sizing:content-box}.r{height:18px;white-space:pre;display:flex}.r i{font-style:normal;display:block;width:9.03px;height:18px;overflow:hidden;flex:none}.r span{flex:none;letter-spacing:0}`

// ==================================================================================================
// The shared look. Every section uses these, so the same style looks the same in all seven.
export const S = JSON.parse(fs.readFileSync(new URL('./sample.json', import.meta.url)))
export const _ = []
export const sp = n => [' '.repeat(Math.max(0,n)),'ink']
export const usd = n => '$'+n.toFixed(2)
export const sum = a => a.reduce((x,y)=>x+y,0)
export const secs = t => t.split(':').reduce((a,b)=>a*60+ +b,0)
/** one mark for each meaning: look at this, failed, fine, still running */
export const MARK = { look:['◆','watch b'], bad:['✗','act b'], ok:['✓','good b'], run:['◐','dim'] }
/** text with *bold* parts, wrapped. A no-break space keeps words together. */
export function prose(text, w=58, lead=[]) { let b=false; const out=[[...lead]]; let n=rowLen(lead)
  text.split(' ').forEach((word,i)=>{ const parts=[]; word.split('*').forEach((t,j)=>{ if(j) b=!b; if(t) parts.push([t,b?'ink b':'ink']) }); const l=rowLen(parts)
    if(i&&n+1+l>w){ out.push([]); n=0 } else if(i){ const r=out.at(-1), s=r.at(-1)[1]===parts[0][1]?s0(r):'ink'; r.push([' ',s]); n++ }
    out.at(-1).push(...parts); n+=l })
  return out.map(join) }
const s0 = r => r.at(-1)[1]
/** neighbours with the same style become one segment */
export const join = r => r.reduce((a,[t,s])=>{ const p=a.at(-1); if(p&&p[1]===s) p[0]+=t; else a.push([t,s]); return a },[])
export const indent = (rows,n=2) => rows.map(r=>[sp(n),...r])
/** the next step, always in the same words and colour */
export const next = (text,w=58) => prose(text,w,[['Next: ','accent b']])
export const PUSH = 'ask Claude to push again, and allow it this time.'
export const keys = (...k) => k.flatMap(([a,b],i)=>[...(i?[sp(2)]:[]),...btn(a,b)])
export const P = ['p','Put the prompt in the box'], SNOOZE=['s','Snooze'], WHY=['w','Why?'], MCP=['m','Put /mcp in the box']
export const ACT = keys(P,SNOOZE,WHY)
/** the prompt itself, set off by a bar */
export const card = (w=56) => [...prose(S.nudge.fix_prompt,w).map(r=>[['▎ ','accent'],...r]),[['▎ ','accent'],[`Then ${S.nudge.then}.`,'dim']]]

/** 1 Calm rows: two columns for a mark, then label, value, solid bar, note */
export const calmRow = (label, value='', frac=null, note='', {mark,hot,bar}={}) => [
  ...(mark?[[mark[0]+' ',mark[1]]]:[sp(2)]), [padR(label,18),hot?'ink b':'ink'], [padL(value,8),'ink b'], sp(2),
  ...(frac===null?[sp(11)]:cellbar(frac,11,bar||(hot?'r4':'dim'))), sp(2), ...(Array.isArray(note)?note:[[note,hot?'watch':'dim']]) ]
export const calmHead = (mark, text, right='') => lr([[mark[0]+' ',mark[1]],[text,'ink b']],[[right,'dim']])
/** small headings over the value and the note column */
export const calmCols = (label, value='', note='') => [sp(2),[padR(label,18),'dim'],[padL(value,8),'dim'],sp(15),[note,'dim']]

/** 4 Ledger: bars are three quarters of a row high, so bars on neighbouring rows stay apart */
export const cellbar = (f,w,st='dim') => { const n=f>0?Math.max(1,Math.round(Math.min(1,f)*w)):0; return [['▆'.repeat(n),st],['▆'.repeat(w-n),'track']].filter(([t])=>t) }
export const RULE = [['─'.repeat(60),'rule']]
/** check tables: mark, label, value, solid bar, share, note */
export const ledHead = (a,b,c,d) => [sp(2),[padR(a,18)+padL(b,7)+'  '+padR(c,13)+' '+d,'dim']]
export const ledRow = (label, now, frac, note='', {hot,share=true}={}) => [ hot?['◆ ','watch b']:sp(2), [padR(label,18),hot?'ink b':'ink'], [padL(now,7),hot?'ink b':'ink'], sp(2),
  ...(frac===null?[sp(13)]:[...cellbar(frac,8,hot?'r4':'dim'),[share?padL(Math.round(frac*100)+'%',5):sp(5)[0],'dim']]), sp(1), [note,hot?'watch':'dim'] ]

/** 2 Warm hero: one set of digits, five rows high, strokes two columns wide, always plain text colour */
const PX = { 0:'###|# #|# #|# #|###', 1:'## | # | # | # |###', 2:'###|  #|###|#  |###', 3:'###|  #|###|  #|###', 4:'# #|# #|###|  #|  #', 5:'###|#  |###|  #|###',
  6:'###|#  |###|# #|###', 7:'###|  #|  #|  #|  #', 8:'###|# #|###|# #|###', 9:'###|# #|###|  #|###', '.':' | | | |#', '×':'   |   |# #| # |# #', k:'#  |# #|## |# #|# #' }
const DOLLAR = ['▄▄██▄▄','██▀▀▀▀','██████','▄▄▄▄██','▀▀██▀▀']
const PERCENT = ['██  ▄█▀','██ ▄█▀ ','  ▄█▀  ',' ▄█▀ ██','▄█▀  ██']
export const big = t => Array.from({length:5},(_,r)=>[...t].map(c=>c==='$'?DOLLAR[r]:c==='%'?PERCENT[r]:[...PX[c].split('|')[r]].map(x=>x==='#'?'██':'  ').join('')).join('  '))
/** a sheet of cells to write on at fixed places */
export function sheet(h, w=60) { const g=Array.from({length:h},()=>Array.from({length:w},()=>[' ','ink']))
  const put=(r,x,t,s='ink')=>[...t].forEach((c,i)=>{ if(!g[r]||x+i<0||x+i>=w) throw new Error(`"${t}" does not fit at ${r},${x}`); if(c===' '&&!s.includes('bg:')) return; g[r][x+i]=[c,s] })
  return { put, right:(r,x,t,s)=>put(r,x-len(t),t,s), paste:(r,x,rows)=>rows.forEach((row,k)=>{ let p=x; for(const [t,s] of row){ put(r+k,p,t,s); p+=len(t) } }), big:(r,x,t)=>big(t).forEach((l,k)=>put(r+k,x,l)), rows:()=>g.map(join) } }

/** 5 Timeline: 14 turns, three columns each, one column between them */
export const TURNS = S.session.turn
export const X = t => 4*(t-1)+1
/** stacks of half-row bricks. cols[i] = styles from the bottom up */
export const bricks = (cols, rows, w=3, gap=1) => Array.from({length:rows},(_,r)=>cols.flatMap((c,i)=>{ const lo=c[2*(rows-1-r)], up=c[2*(rows-1-r)+1]
  return [ up&&up===lo?['█'.repeat(w),lo]:up?['▄'.repeat(w),`${lo} bg:${up}`]:lo?['▄'.repeat(w),lo]:sp(w), ...(i<cols.length-1&&gap?[sp(gap)]:[]) ] }))
export const stack = (...p) => p.flatMap(([n,s])=>Array(n).fill(s))
export const axis = (strong=[]) => Array.from({length:TURNS},(_,i)=>[padR(padL(String(i+1),2),i<TURNS-1?4:3),strong.includes(i+1)?'ink b':'dim'])
/** lines from turns down to their words; each line stays in the middle column of its turn. marks: {turn, mark, title, sub, open} */
export function leads(marks, gap=0) { const h=1+marks.length*(2+gap)-gap, s=sheet(h)
  marks.forEach((m,i)=>{ const y=1+i*(2+gap), x=X(m.turn), tint=m.open?'act':'rule'; for(let r=0;r<y;r++) s.put(r,x,'│',tint)
    const l=2+len(m.title), right=l+1>x-1, at=right?x+2:0
    if(right) s.put(y,x,'╰',tint); else s.put(y,l+1,'─'.repeat(x-l-1)+'╯',tint)
    s.put(y,at,...m.mark); s.put(y,at+2,m.title,m.open?'ink b':'ink'); if(m.sub) s.put(y+1,at+2,m.sub,'dim')
    const end=at+2+Math.max(right?len(m.title):0,len(m.sub||'')); if(marks[i+1]&&end>=X(marks[i+1].turn)) throw new Error('crosses a line: '+m.title+' / '+m.sub) })
  return s.rows() }
