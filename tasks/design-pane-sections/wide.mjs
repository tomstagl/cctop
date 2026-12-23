// The wide Overview (100 columns and more) for #79: Overview 7 in plain cells, three layouts and a long session.
// node wide.mjs <out folder> : writes wide-{dark,light}.{html,png}. The session is invented (sample.json).
import fs from 'fs'; import {execFileSync} from 'child_process'
import {S,TOKENS,html,vars,CSS,sheet,usd,len,rowLen,ramp} from './kit.mjs'
const W=105, V=['','▁','▂','▃','▄','▅','▆','▇','█']
const day={n:14, cost:S.turn_cost_usd, ctx:S.context_k_per_turn, rebuilt:[6], helper:S.agents.rows.map(r=>r.turn), failed:{Bash:S.tools.failed_in_turns}, first:1, older:null,
  tools:{Bash:[1,1,2,2,3,3,4,4,4,3,8,6,7,4],Read:[2,4,5,4,3,4,3,3,5,1,1,2,2,2],Edit:[0,0,1,0,3,1,2,2,2,2,2,3,2,2],Other:[1,1,1,1,2,0,1,0,1,0,2,0,1,2]}}
// 60 turns: the newest 13 as they are, the 47 before them as one averaged column in front.
const long={...day, first:47, older:47, rebuilt:[52], helper:[51,57,60], cost:[0.62,...day.cost.slice(1)], ctx:[96,...day.ctx.slice(1)],
  failed:{Bash:[57,59]}, tools:Object.fromEntries(Object.entries(day.tools).map(([k,v])=>[k,[2,...v.slice(1)]]))}
const turnOf=(d,i)=>d.first+i, isOld=(d,i)=>d.older&&i===0
/** one column chart: values on `rows` rows at x,y; tw cells a turn, the last one a gap */
function chart(sh,d,{x,y,rows,tw,vals,max,ink,limit}){
  vals.forEach((v,i)=>{ const e=Math.max(1,Math.round(v/max*rows*8)); for(let r=0;r<rows;r++){ const l=Math.min(8,e-(rows-1-r)*8); if(l>0) sh.put(y+r,x+i*tw,(ink(i)==='act'?(l>=4?'▚':'▖'):V[l]).repeat(tw-1),ink(i)) } })
  if(limit){ const r=rows-1-Math.floor(limit.v/max*rows); for(let c=x;c<x+vals.length*tw;c+=2){ const i=Math.floor((c-x)/tw), h=vals[i]/max*rows*8; if(h<=(rows-1-r)*8) sh.put(y+r,c,'━','watch') } sh.put(y+r,x+vals.length*tw,limit.name,'watch') } }
const costInk=(d,i)=>d.rebuilt.includes(turnOf(d,i))?'act':d.helper.includes(turnOf(d,i))?'accent':isOld(d,i)?'dim':ramp(d.cost[i]/Math.max(...d.cost))
const ctxInk=(d,i)=>isOld(d,i)?'dim':d.ctx[i]>300?'watch':'r2'
const axis=(sh,d,y,x,tw)=>d.cost.forEach((_,i)=>{ const t=isOld(d,i)?'‹'+d.older:String(turnOf(d,i)); sh.put(y,x+i*tw,t,i===d.n-1?'ink b':'dim') })
const cache=(sh,d,y,x,tw)=>d.cost.forEach((_,i)=>sh.put(y,x+i*tw,(d.rebuilt.includes(turnOf(d,i))?'▚':!d.older&&i===0?'▄':'█').repeat(tw-1),d.rebuilt.includes(turnOf(d,i))?'act':!d.older&&i===0?'dim':'good'))
const toolRow=(sh,d,y,x,tw,t)=>d.tools[t].forEach((n,i)=>{ const bad=(d.failed[t]||[]).includes(turnOf(d,i)); if(n) sh.put(y,x+i*tw,bad?'▚'.repeat(tw-1):V[Math.min(8,n)].repeat(tw-1),bad?'act':isOld(d,i)?'dim':'r2') })
const total=(d,t)=>d.older?({Bash:231,Read:188,Edit:97,Other:52})[t]:d.tools[t].reduce((a,b)=>a+b,0)
const spent=d=>d.older?'$44.10':usd(S.session.spent_usd)
function top(sh){ sh.put(0,0,'▄'.repeat(W),'watch'); sh.put(1,0,' '.repeat(W),'oninv bg:watch'); sh.put(1,2,S.nudge.title,'oninv bg:watch b'); sh.right(1,W-2,'saves about $1.80 per turn','oninv bg:watch'); sh.put(2,0,'▀'.repeat(W),'watch')
  let x=0; for(const [k,l] of [['p','Put the prompt in the box'],['s','Snooze'],['w','Why?']]){ sh.put(4,x,` ${k} `,'oninv bg:dim b'); sh.put(4,x+3,` ${l} `,'ink bg:track'); x+=len(l)+7 } }
const verdict=(sh,y,x,lvl,text,todo)=>{ sh.put(y,x,lvl,(lvl==='Good'?'good':'watch')+' b'); sh.put(y,x+7,text); if(todo) sh.put(y,x+8+len(text),todo,'ink b') }
const footer=(sh,d,y)=>{ const n=turnOf(d,d.n-1), a=`Turn ${n} (now):`; sh.put(y,0,a,'ink b'); sh.put(y,len(a)+1,`${usd(d.cost.at(-1))}, 10 calls, 412k context, 1 helper`); sh.right(y,W,'Limits: 41% of 5 hours, 28% of the week','dim') }
const TW4=4, L=8

/** A: the charts on the left on one axis, the words of each chart beside it */
function beside(d){ const sh=sheet(27,W), cx=L+d.n*TW4, tx=cx+7; top(sh)
  sh.put(6,0,'500k','dim'); sh.put(11,0,'0','dim'); chart(sh,d,{x:L,y:6,rows:6,tw:TW4,vals:d.ctx,max:500,ink:i=>ctxInk(d,i),limit:{v:300,name:'300k'}})
  sh.put(6,tx,'Context','ink b'); sh.put(6,tx+9,'412k of 1M'); verdict(sh,7,tx,'Watch','Every call re-reads it.'); sh.put(8,tx+7,'Do: start fresh soon.','ink b'); sh.put(10,tx+7,'About 12 turns until','dim'); sh.put(11,tx+7,'Claude shortens the chat','dim')
  sh.put(13,0,'$2.33','dim'); sh.put(17,0,'$0','dim'); chart(sh,d,{x:L,y:13,rows:5,tw:TW4,vals:d.cost,max:2.33,ink:i=>costInk(d,i)}); axis(sh,d,18,L,TW4)
  sh.put(13,tx,'Cost','ink b'); sh.put(13,tx+9,`${spent(d)}, at API prices`); verdict(sh,14,tx,'Watch',d.older?'4 times a typical turn.':'Already 5 times turn 1.'); sh.put(15,tx+7,'Do: /clear between tasks.','ink b')
  sh.put(17,tx+7,'■','accent'); sh.put(17,tx+9,'helper','dim'); sh.put(17,tx+17,'▚','act'); sh.put(17,tx+19,'rebuilt, failed','dim')
  sh.put(20,0,'Cache','ink b'); cache(sh,d,20,L,TW4); sh.put(20,cx+1,'97%'); verdict(sh,20,tx,'Good',`Rebuilt once, in turn ${d.rebuilt[0]}.`)
  Object.keys(d.tools).forEach((t,k)=>{ sh.put(21+k,0,t,'ink b'); toolRow(sh,d,21+k,L,TW4,t); sh.right(21+k,cx+4,String(total(d,t))) })
  verdict(sh,21,tx,'Watch','2 calls failed, git push'); sh.put(22,tx+7,'is still open.'); sh.put(23,tx+7,'Do: allow it.','ink b'); sh.put(24,tx+7,'taller = more calls','dim')
  footer(sh,d,26); return sh.rows() }

/** B: two columns, the same axis twice */
function pair(d){ const sh=sheet(22,W), R=54, tw=3; top(sh)
  for(const x of [0,R]){ if(x) for(let y=6;y<20;y++) sh.put(y,R-2,'│','rule') }
  sh.put(6,0,'Context','ink b'); sh.put(6,9,'412k of 1M'); sh.right(6,50,'about 12 turns left','dim'); verdict(sh,7,0,'Watch','Every call re-reads it.','Do: start fresh.')
  sh.put(8,0,'500k','dim'); sh.put(12,0,'0','dim'); chart(sh,d,{x:L,y:8,rows:5,tw,vals:d.ctx,max:500,ink:i=>ctxInk(d,i)})
  sh.put(14,0,'Cache','ink b'); cache(sh,d,14,L,tw); axis(sh,d,15,L,tw); verdict(sh,16,0,'Good','97% reused. Rebuilt once, in turn 6.')
  sh.put(6,R,'Cost','ink b'); sh.put(6,R+9,`${spent(d)} so far, at API prices`); verdict(sh,7,R,'Watch','5 times turn 1.','Do: /clear between tasks.')
  sh.put(8,R,'$2.33','dim'); sh.put(12,R,'$0','dim'); chart(sh,d,{x:R+L,y:8,rows:5,tw,vals:d.cost,max:2.33,ink:i=>costInk(d,i)})
  Object.keys(d.tools).forEach((t,k)=>{ sh.put(14+k,R,t,'ink b'); toolRow(sh,d,14+k,R+L,tw,t) }); axis(sh,d,18,R+L,tw); verdict(sh,19,R,'Watch','2 failed, git push open.','Do: allow it.')
  footer(sh,d,21); return sh.rows() }

/** C: the 62-column page, stretched */
function stretched(d){ const sh=sheet(37,W), tw=6, cx=L+d.n*tw; top(sh)
  sh.put(6,0,'Context','ink b'); sh.put(6,9,'412k of 1M'); sh.right(6,W,'about 12 turns until Claude shortens the chat','dim'); verdict(sh,7,0,'Watch','Every call re-reads all of it.','Do: start fresh soon.')
  sh.put(8,0,'500k','dim'); sh.put(13,0,'0','dim'); chart(sh,d,{x:L,y:8,rows:6,tw,vals:d.ctx,max:500,ink:i=>ctxInk(d,i),limit:{v:300,name:'300k'}})
  sh.put(15,0,'Cost','ink b'); sh.put(15,9,`${spent(d)} so far, at API prices`); sh.right(15,W,'last turn $2.33','dim'); verdict(sh,16,0,'Watch','Already 5 times turn 1.','Do: /clear between tasks.')
  sh.put(17,0,'$2.33','dim'); sh.put(22,0,'$0','dim'); chart(sh,d,{x:L,y:17,rows:6,tw,vals:d.cost,max:2.33,ink:i=>costInk(d,i)}); axis(sh,d,23,L,tw)
  sh.put(25,0,'Cache','ink b'); cache(sh,d,25,L,tw); sh.right(25,W,'97%'); verdict(sh,26,0,'Good','97% reused. Rebuilt once, in turn 6, for $0.21.')
  Object.keys(d.tools).forEach((t,k)=>{ sh.put(28+k,0,t,'ink b'); toolRow(sh,d,28+k,L,tw,t); sh.right(28+k,W,String(total(d,t))) }); verdict(sh,32,0,'Watch','2 calls failed, git push is still open.','Do: allow it.')
  sh.put(34,0,'■','accent'); sh.put(34,2,'with a helper','dim'); sh.put(34,18,'▚','act'); sh.put(34,20,'rebuilt or failed','dim'); footer(sh,d,36); return sh.rows() }

const boards=[['A · Words beside the charts (recommended)','One turn axis, every sentence next to its chart. 27 rows.',beside(day)],['B · Two columns','Shortest, 22 rows, but the turn axis exists twice and turns are narrower.',pair(day)],['C · The narrow page, stretched','Same order as at 62 columns, 37 rows, mostly wider bars.',stretched(day)],['A with 60 turns','The newest 13 turns, and one grey column in front: the average of the 47 before them.',beside(long)]]
for(const [n,,rows] of boards) rows.forEach((r,i)=>{ if(rowLen(r)>W) throw new Error(`${n} row ${i}: ${rowLen(r)}`) })
const out=process.argv[2]; fs.mkdirSync(out,{recursive:true})
for(const m of ['dark','light']){ const f=`${out}/wide-${m}.html`, ink=m==='dark'?'#fff':'#000'
  fs.writeFileSync(f,`<!doctype html><meta charset=utf8><title>Wide Overview, ${m}</title><style>body{margin:0;display:grid;grid-template-columns:repeat(2,max-content);gap:28px;padding:20px;background:${m==='dark'?'#000':'#ddd'};${vars(m)}}${CSS}.t{width:${W*9.03}px}h3,p{font:600 17px Helvetica;color:${ink};margin:0 0 4px}p{font-weight:400;font-size:14px;margin-bottom:8px}</style>`+boards.map(([n,t,r])=>`<div><h3>${n}</h3><p>${t}</p><div class=t>${html(r)}</div></div>`).join(''))
  execFileSync('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',['--headless=new','--disable-gpu',`--user-data-dir=${out}/chr`,`--screenshot=${out}/wide-${m}.png`,'--window-size=2020,1360','--hide-scrollbars','file://'+f],{stdio:'ignore',timeout:40000}) }
fs.rmSync(`${out}/chr`,{recursive:true,force:true}); console.log(boards.map(b=>`${b[0]}: ${b[2].length} rows`).join('\n'))
