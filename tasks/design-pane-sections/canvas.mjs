// node canvas.mjs [sections...] : writes canvas/project/ from sections/*.mjs
import fs from 'fs'; import {TOKENS,check} from './kit.mjs'
const ALL=['coach','overview','tools','agents','files','events','advisor'], ids=process.argv.length>2?process.argv.slice(2):ALL
const NAME=s=>s[0].toUpperCase()+s.slice(1), CW=9, RH=18, PAD=16
const esc=s=>s.replace(/&/g,'&amp;').replace(/</g,'&lt;').replace(/\{\{/g,'{ {')
const Vb='▁▂▃▄▅▆▇█', Hb='▏▎▍▌▋▊▉'
const cell=(t,ink,bg,b,u)=>{ // runs of equal block characters become one drawn box, so no font can break a chart
  const n=[...t].length, w=`display:inline-block;flex:none;width:${n*CW}px;height:${RH}px;`, c=t[0]
  if(Vb.includes(c)){const p=(Vb.indexOf(c)+1)/8*100; return `<span style="${w}background:${p===100?ink:`linear-gradient(to top,${ink} ${p}%,${bg||'transparent'} ${p}%)`}"></span>`}
  if(Hb.includes(c)){const p=(Hb.indexOf(c)+1)/8*100; return `<span style="${w}background:linear-gradient(to right,${ink} ${p}%,${bg||'transparent'} ${p}%)"></span>`}
  if(c==='▀') return `<span style="${w}background:linear-gradient(to bottom,${ink} 50%,${bg||'transparent'} 50%)"></span>`
  if(c==='━'||c==='─'||c==='╌'||c==='┄'){const h=c==='━'?3:1; return `<span style="${w}background:linear-gradient(${ink},${ink}) 0 50%/100% ${h}px no-repeat${bg?`,${bg}`:''}"></span>`}
  return `<span style="${w}color:${ink};${bg?`background:${bg};`:''}${b?'font-weight:700;':''}${u?'text-decoration:underline;':''}">${esc(t)}</span>` }
const solo=/[^\x20-\x7e\u00a0-\u00ff…–—‘’“”•·]/u
const line=(r,T)=>`<div style="display:flex;height:${RH}px">`+r.flatMap(([t,s])=>{const p=(s||'ink').split(' '),ink=T[p.find(x=>T[x])||'ink'],bgk=p.find(x=>x.startsWith('bg:')),bg=bgk&&T[bgk.slice(3)]
  const out=[];let run='';const flush=()=>{if(run)out.push(cell(run,ink,bg,p.includes('b'),p.includes('u')));run=''}
  for(const ch of t){const block=(Vb+Hb+'▀━─╌┄').includes(ch); if(block){if(run&&run[0]!==ch)flush();run+=ch}else if(solo.test(ch)){flush();out.push(cell(ch,ink,bg,p.includes('b'),p.includes('u')))}else{if(run&&((Vb+Hb+'▀━─╌┄').includes(run[0])))flush();run+=ch}}
  flush();return out}).join('')+'</div>'
const tabs=id=>{const r=[];ALL.forEach(s=>r.push(s===id?[` ${NAME(s)} `,'oninv bg:ink b']:[` ${NAME(s)} `,'dim']));return r}
const W=60*CW+2*PAD, out='canvas/project'; fs.rmSync('canvas',{recursive:true,force:true}); fs.mkdirSync(out,{recursive:true})
const boards={},order=[],notes={},pages=[]
for(const id of ids){ const {default:ds,mix}=await import(`./sections/${id}.mjs?${process.pid}`); const bad=[...ds,...(mix?[mix]:[])].flatMap(check); if(bad.length) throw new Error(id+': '+bad.join('; '))
  pages.push({id,name:NAME(id)}); const H=(Math.max(...ds.map(d=>d.rows.length))+2)*RH+2*PAD
  notes[`t-${id}`]={x:0,y:-260,text:`${NAME(id)}: five versions`,kind:'title1',maxW:5*W+4*80,page:id}
  const page=(title,w,h,body,bg)=>`<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<title>${esc(title)}</title>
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
<div style="width:${w}px;height:${h}px;box-sizing:border-box;display:flex;gap:80px;background:${bg};font-family:'JetBrains Mono',Menlo,Consolas,monospace;font-size:15px;line-height:${RH}px;white-space:pre;overflow:hidden">${body}</div>
</x-dc>
<script type="text/x-dc" data-dc-script data-props='{"$preview":{"width":${w},"height":${h}}}'>
class Component extends DCLogic {
renderVals() { return {}; }
}
</script>
</body>
</html>
`
  const pane=(d,T,h=H)=>`<div style="flex:none;width:${W}px;height:${h}px;box-sizing:border-box;padding:${PAD}px;background:${T.surface};color:${T.ink}">${line(tabs(id),T)}<div style="height:${RH}px"></div>${d.rows.map(r=>line(r,T)).join('')}</div>`
  ds.forEach((d,i)=>{ const f=order.length?`${id}-${i+1}.dc.html`:'Main.dc.html', x=i*(W+80), title=`${NAME(id)} ${i+1} · ${d.name}`
    fs.writeFileSync(`${out}/${f}`,page(title,W,H,pane(d,TOKENS.dark),TOKENS.dark.surface)); boards[f]={x,y:0,w:W,h:H,title,page:id}; order.push(f)
    notes[`n-${id}-${i+1}`]={x,y:H+30,w:W,text:`${d.idea}\n\nGood for: ${d.good_for}\n\nGives up: ${d.gives_up}\n\nWhen empty: ${d.empty}`,size:'s',fill:'gray',page:id} })
  const f=`${id}-light.dc.html`, w=5*W+320; fs.writeFileSync(`${out}/${f}`,page(`${NAME(id)}, light theme`,w,H,ds.map(d=>pane(d,TOKENS.light)).join(''),'#e9e5db'))
  boards[f]={x:0,y:H+520,w,h:H,title:`${NAME(id)} 1 to 5 in the light theme`,page:id}; order.push(f)
  if(mix){ const h=(mix.rows.length+2)*RH+2*PAD, x=5*(W+80), title=`${NAME(id)} 6 · ${mix.name}`
    for(const [m,g,y,t] of [['dark',`${id}-6.dc.html`,0,title],['light',`${id}-6-light.dc.html`,H+520,title+' · light']]){ fs.writeFileSync(`${out}/${g}`,page(t,W,h,pane(mix,TOKENS[m],h),TOKENS[m].surface)); boards[g]={x,y,w:W,h,title:t,page:id}; order.push(g) }
    notes[`n-${id}-6`]={x,y:h+30,w:W,text:`${mix.idea}\n\nGood for: ${mix.good_for}\n\nGives up: ${mix.gives_up}\n\nWhen empty: ${mix.empty}`,size:'s',fill:'green',page:id} } }
fs.writeFileSync(`${out}/canvas.json`,JSON.stringify({v:3,createdOnFiles:{v:1,at:new Date().toISOString().slice(0,19)+'Z'},title:'cctop pane: five designs per section',launch:{view:'canvas',page:ids[0]},pages,boards,order,notes,designSystems:[]}))
console.log(order.length,'boards; tabs row',tabs('coach').reduce((n,[t])=>n+t.length,0),'columns;',(fs.readdirSync(out).reduce((n,f)=>n+fs.statSync(`${out}/${f}`).size,0)/1e6).toFixed(1),'MB')
