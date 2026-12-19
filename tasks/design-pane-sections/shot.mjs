// node shot.mjs <section> : checks sections/<section>.mjs and writes shots/<section>-{dark,light}.png (five designs side by side)
import {check,html,vars,CSS} from './kit.mjs'; import fs from 'fs'; import {execFileSync} from 'child_process'
const id=process.argv[2]; const D=import.meta.dirname; const {default:ds}=await import(`./sections/${id}.mjs?${process.pid}`)
const errs=[...(ds.length===5?[]:[`${ds.length} designs, need 5`]),...ds.flatMap(check)]; if(errs.length){console.log(errs.join('\n'));process.exit(1)}
fs.mkdirSync(D+'/shots',{recursive:true}); const rows=Math.max(...ds.map(d=>d.rows.length))
for(const m of ['dark','light']){ const f=`${D}/shots/${id}-${m}.html`; fs.writeFileSync(f,`<meta charset=utf8><style>body{margin:0;display:flex;gap:16px;padding:16px;background:${m==='dark'?'#000':'#ddd'};${vars(m)}}${CSS}h3{font:600 15px Helvetica;color:${m==='dark'?'#fff':'#000'};margin:0 0 6px}.t{height:${rows*18}px}</style>`+ds.map((d,i)=>`<div><h3>${i+1} ${d.name}</h3><div class=t>${html(d.rows)}</div></div>`).join(''))
 execFileSync('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',['--headless=new','--disable-gpu',`--user-data-dir=${D}/chr-${id}`,`--screenshot=${D}/shots/${id}-${m}.png`,`--window-size=${16+5*582},${rows*18+90}`,'--hide-scrollbars','file://'+f],{stdio:'ignore',timeout:40000}) }
console.log('ok',id,ds.map(d=>d.rows.length+' rows').join(', '))
