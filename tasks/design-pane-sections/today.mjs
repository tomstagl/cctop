// The Overview built on today's page (the maintainer's screenshot): the same charts, as pictures, on one shared turn axis.
// node today.mjs : writes canvas/project/overview-{6,7}.dc.html and adds them to the live index given as argv[2]
import fs from 'fs'; import {TOKENS,S,usd} from './kit.mjs'
const T=TOKENS.dark, CW=9, RH=18, PAD=16, W=60*CW+2*PAD, N=14, LX=10, TW=3   // label 10 columns, 14 turns of 3, total 8
const tools={Bash:[1,1,2,2,3,3,4,4,4,3,8,6,7,4],Read:[2,4,5,4,3,4,3,3,5,1,1,2,2,2],Edit:[0,0,1,0,3,1,2,2,2,2,2,3,2,2],Other:[1,1,1,1,2,0,1,0,1,0,2,0,1,2]}
const per=S.tools.calls_per_turn; per.forEach((n,i)=>{const s=Object.values(tools).reduce((a,r)=>a+r[i],0); if(s!==n) throw new Error(`turn ${i+1}: ${s} calls, sample says ${n}`)})
const failed={Bash:S.tools.failed_in_turns}, helpers=S.agents.rows.map(r=>r.turn), rebuilt=S.cache.rebuilds.map(r=>r.turn), cost=S.turn_cost_usd, ctx=S.context_k_per_turn
const LOOK={ 6:{name:"Today's page, tidied",bar:'#63b3b3',helper:'#a78bd6',bad:T.act,past:'#e3a83b',pill:'#78bf80',heat:['#26393b','#2f5557','#3f7f80','#63b3b3','#8fe0dd'],note:"Your screenshots, tidied: the same charts and colours, but all on one turn axis. Read a turn from top to bottom: what it cost, whether the cache held, which tools ran."},
 7:{name:"Today's page, warm colours",bar:'#e0bf83',helper:'#a78bd6',bad:T.act,past:'#e79d48',pill:'#78bf80',heat:['#33302a','#5c5140','#8d7650','#bf9c62','#f0cf92'],note:'The same page in the warm colours of your Coach version, so both pages look like one tool.'} }
const esc=s=>s.replace(/&/g,'&amp;').replace(/</g,'&lt;')
const build=L=>{ const DOT=L.past==='#e79d48'?'#fff3d6':'#ffe08a'; let y=0; const out=[]
  const txt=(x,t,c=T.ink,o='')=>out.push(`<span style="position:absolute;left:${PAD+x*CW}px;top:${PAD+y*RH}px;color:${c};${o}">${esc(t)}</span>`)
  const right=(x,t,c,o)=>txt(x-[...t].length,t,c,o)
  const box=(px,py,w,h,c,o='')=>out.push(`<div style="position:absolute;left:${PAD+px}px;top:${PAD+py}px;width:${w}px;height:${h}px;background:${c};${o}"></div>`)
  const B='font-weight:700;', key=(x,k,l)=>{txt(x,` ${k} `,T.surface,`${B}background:${T.dim};`);txt(x+3,` ${l} `,T.ink,`background:${T.track};`);return x+3+l.length+2+2}
  const tx=i=>(LX+i*TW)*CW
  let x=0; for(const s of ['Coach','Overview','Tools','Agents','Files','Events','Advisor']){ txt(x,` ${s} `,s==='Overview'?T.surface:T.dim,s==='Overview'?`${B}background:${T.ink};`:''); x+=s.length+2 }
  y=2; box(0,y*RH,60*CW,2*RH,T.watch,'border-radius:6px;'); out.push(`<span style="position:absolute;left:${PAD+2*CW}px;top:${PAD+y*RH+RH/2}px;color:${T.surface};font-weight:700">${S.nudge.title}</span>`)
  out.push(`<span style="position:absolute;right:${PAD+2*CW}px;top:${PAD+y*RH+RH/2}px;color:${T.surface}">saves about $1.80 per turn</span>`)
  y=5; x=key(0,'p','Put the prompt in the box'); x=key(x,'s','Snooze'); key(x,'w','Why?')
  const say=(lvl,t,todo='')=>{ if(8+t.length+todo.length>60) throw new Error('too long: '+t);  txt(0,lvl,lvl==='Good'?T.good:T.watch,B); txt(7,t,T.ink); if(todo) txt(7+[...t].length+1,todo,T.ink,B) }
  const mid=i=>tx(i)+TW*CW/2-1, leg=(x,c,t,r='3px')=>{box(x*CW,y*RH+4,10,10,c,`border-radius:${r};`);txt(x+2,t,T.dim);return x+2+t.length+2}
  // context: today's curve, on the same turn axis as everything below it
  y=7; txt(0,'Context',T.ink,B); txt(LX,`${S.context.used_k}k of 1M`,L.bar); right(60,`about ${S.context.turns_until_autocompact} turns left`,T.dim)
  y=8; say('Watch','Every call re-reads all of it.','Do: start fresh soon.')
  const ct=9, CH=5*RH, cy=k=>Math.round(CH-k/500*CH), p=S.context.parts_k, base=p['system + tools']+p['memory + skills'], x0=tx(0), x1=mid(N-1), pts=ctx.map((k,i)=>`${(i?mid(i):x0)-x0},${cy(k)}`)
  y=ct; txt(0,'500k',T.dim); y=ct+4; txt(0,'0',T.dim); y=ct+1; y=ct
  out.push(`<svg style="position:absolute;left:${PAD+x0}px;top:${PAD+ct*RH}px" width="${N*TW*CW+8}" height="${CH+2}" viewBox="0 0 ${N*TW*CW+8} ${CH+2}"><polygon points="0,${CH} ${pts.join(' ')} ${x1-x0},${CH}" fill="${L.bar}" fill-opacity="0.22"></polygon><rect x="0" y="${cy(base)}" width="${x1-x0}" height="${CH-cy(base)}" fill="${T.dim}" fill-opacity="0.75"></rect><line x1="0" x2="${N*TW*CW}" y1="${cy(300)}" y2="${cy(300)}" stroke="${T.watch}" stroke-width="1.5" stroke-dasharray="6 5"></line><polyline points="${pts.join(' ')}" fill="none" stroke="${L.bar}" stroke-width="2.5" stroke-linejoin="round"></polyline><circle cx="${x1-x0}" cy="${cy(ctx.at(-1))}" r="5" fill="${T.ink}"></circle></svg>`)
  out.push(`<span style="position:absolute;left:${PAD+(LX+N*TW+1)*CW}px;top:${PAD+ct*RH+cy(300)-9}px;color:${T.watch}">300k</span>`)
  // cost per turn
  y=15; txt(0,'Cost',T.ink,B); txt(LX,`${usd(S.session.spent_usd)} so far`,L.bar); right(60,`last turn ${usd(cost.at(-1))}`,T.dim)
  y=16; say('Watch',`Already ${Math.round(cost.at(-1)/cost[0])} times turn 1.`,'Do: /clear between tasks.')
  const top=17, H=5*RH, max=Math.max(...cost)
  y=top; txt(0,usd(max),T.dim); y=top+4; txt(0,'$0',T.dim)
  cost.forEach((c,i)=>{const h=Math.max(4,Math.round(c/max*(H-6))), k=helpers.includes(i+1)?L.helper:rebuilt.includes(i+1)?L.bad:L.bar; box(tx(i)+2,top*RH+H-h,TW*CW-5,h,k,'border-radius:4px 4px 0 0;')
    if(ctx[i]>300) box(tx(i)+TW*CW/2-4,top*RH+H-h+5,7,7,T.surface,`border-radius:50%;box-shadow:inset 0 0 0 5px ${DOT};`)})
  box(LX*CW,top*RH+H,N*TW*CW,1,T.rule)
  y=top+5; for(let i=0;i<N;i++) txt(LX+i*TW+(i<9?1:0.5),String(i+1),i===N-1?T.ink:T.dim,i===N-1?B:'')
  y=top+6; x=leg(0,L.helper,'with a helper'); x=leg(x,L.bad,'rebuilt or failed'); leg(x,DOT,'context past 300k','50%')
  // cache
  y=25; txt(0,'Cache',T.ink,B); for(let i=0;i<N;i++) box(tx(i)+3,y*RH+2,TW*CW-7,14,i===0?T.rule:rebuilt.includes(i+1)?L.bad:L.pill,'border-radius:6px;'); right(60,`${S.cache.reused_pct}%`,T.ink)
  y=26; say('Good',`${S.cache.reused_pct}% reused. Rebuilt once, in turn ${rebuilt[0]}, for ${usd(S.cache.rebuilds[0].usd)}.`)
  // tools
  y=28; const all=Object.values(tools).flat(), hi=Math.max(...all)
  for(const [t,row] of Object.entries(tools)){ txt(0,t,T.ink,B); row.forEach((n,i)=>{const bad=(failed[t]||[]).includes(i+1); box(tx(i)+3,y*RH+2,TW*CW-7,14,n===0?'#1f2226':bad?L.bad:L.heat[Math.min(4,Math.floor((n-1)/hi*5))],'border-radius:4px;')}); right(60,String(row.reduce((a,b)=>a+b,0)),T.ink); y++ }
  txt(LX,'brighter square = more calls',T.dim); y++
  say('Watch','2 calls failed, git push is still open.','Do: allow it.')
  y+=2; txt(0,`Turn ${N} (now):`,T.ink,B); txt(15,`${usd(cost.at(-1))}, ${per.at(-1)} calls, ${ctx.at(-1)}k context, 1 helper`,T.ink)
  y++; txt(0,`Limits: ${S.limits.five_hour_pct}% of 5 hours, ${S.limits.week_pct}% of the week`,T.dim)
  return {rows:y+1,body:out.join('\n')} }
const idx=JSON.parse(fs.readFileSync(process.argv[2])); const O='canvas/project'
for(const n of [6,7]){ const L=LOOK[n],{rows,body}=build(L),h=rows*RH+2*PAD,f=`overview-${n}.dc.html`,title=`Overview ${n} · ${L.name}`
 fs.writeFileSync(`${O}/${f}`,`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>${title}</title>
<script src="./support.js"></script>
</head>
<body>
<x-dc>
<helmet>
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=JetBrains+Mono:wght@400;700&display=swap">
<style>
body{margin:0}
</style>
</helmet>
<div style="position:relative;width:${W}px;height:${h}px;box-sizing:border-box;background:${T.surface};color:${T.ink};font-family:'JetBrains Mono',Menlo,Consolas,monospace;font-size:15px;line-height:${RH}px;white-space:pre;overflow:hidden">
${body}
</div>
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{"$preview":{"width":${W},"height":${h}}}'>
class Component extends DCLogic {
renderVals() { return {}; }
}
</script>
</body>
</html>
`); const x=(n-1)*(W+80); idx.boards[f]={x,y:0,w:W,h,title,page:'overview'}; if(!idx.order.includes(f)) idx.order.push(f)
 idx.notes[`n-overview-${n}`]={x,y:h+30,w:W,size:'s',fill:'green',page:'overview',text:`${L.note}\n\nKept from today: the context curve, the cost bars, the cache row, the tool squares, and one Good or Watch sentence with a Do for each.\n\nChanged: the tip is on top, the legends are one, and the page is about half as long.\n\nGives up: the curve of total spend (only its sum is left), the list of rebuilds and the \"stays warm\" timer.\n\nNeeds a terminal that shows pictures, like today. Others get the same page with square corners.`}
 console.log(f,rows,'rows') }
fs.writeFileSync(`${O}/canvas.json`,JSON.stringify(idx))
