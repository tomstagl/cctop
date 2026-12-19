import {check} from './kit.mjs'
for (const s of ['coach','tools','agents','events']) { const {mix}=await import(`./sections/${s}.mjs`); console.log(s,mix.rows.length,'rows',check(mix,5)) }
