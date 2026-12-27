import {TOKENS} from './kit.mjs'
const L=h=>{const c=[1,3,5].map(i=>parseInt(h.slice(i,i+2),16)/255).map(v=>v<=.04045?v/12.92:((v+.055)/1.055)**2.4);return .2126*c[0]+.7152*c[1]+.0722*c[2]},C=(a,b)=>{a=L(a);b=L(b);return (Math.max(a,b)+.05)/(Math.min(a,b)+.05)}
let low=0;for(const m of ['dark','light']){const t=TOKENS[m];for(const k in t){if(['surface','oninv','rule','track'].includes(k))continue;const need=k[0]==='r'?3:4.5,c=C(t[k],t.surface);if(c<need){low++;console.log(m,k,c.toFixed(1),'LOW')}}};console.log(low?'contrast FAIL':'contrast ok')
