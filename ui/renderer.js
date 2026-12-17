{
const $=s=>document.querySelector(s),$$=s=>[...document.querySelectorAll(s)];
const esc=s=>String(s??'').replace(/[&<>"']/g,c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
const MODES=[
 {id:'clean',n:'Clean',d:'Removes ums and repeats, fixes punctuation. Keeps your words.',p:'Clean up this dictated text: remove filler words (um, uh, like, you know), false starts and repetitions, fix punctuation, capitalization and obvious mis-hearings. Keep the speaker\'s wording, tone and meaning. If the speaker corrects themselves ("no wait, I mean…"), keep only the correction.'},
 {id:'email',n:'Email',d:'Polished, friendly and professional, with paragraphs.',p:'Turn this dictated text into a polished, friendly, professional email body. Use short paragraphs. Keep every fact and request. Do not invent a subject, names or a signature that were not said.'},
 {id:'chat',n:'Chat',d:'Short and casual for Slack, Discord or texts.',p:'Turn this dictated text into a short, casual chat message for Slack or a text. Lowercase is fine, no greeting or sign-off, keep it brief and natural.'},
 {id:'prompt',n:'AI prompt',d:'Clear, structured instructions for Claude Code, Cursor or ChatGPT.',p:'Turn this dictated text into a clear, well-structured prompt for an AI coding assistant. Keep every requirement, file name and technical term exactly. Use short paragraphs or a numbered list of steps where it helps. Do not add requirements that were not said.'},
 {id:'notes',n:'Notes',d:'Bullet points you can scan later.',p:'Turn this dictated text into concise bullet-point notes using "- " bullets. Keep every fact, number, name and action item.'},
 {id:'custom',n:'Custom',d:'Your own instructions, below.',p:''},
 {id:'raw',n:'Raw',d:'Exactly what the engine heard. No AI.',p:''}];
const V=window.voxa;
let plat='',dir='',hasKey=false,keyHint='',hookOn=false,trustedAx=false,secure=false,engineOk=false;
let st={cfg:{engine:'groq',sttModel:'whisper-large-v3',localFallback:true,localBin:'/opt/homebrew/bin/whisper-cli',localModel:'~/.voxa/models/ggml-large-v3-turbo.bin',holdKeys:['ControlLeft','AltLeft'],mic:'',mode:'clean',autoPaste:true,aiClean:true,notify:false,custom:'Write like a confident founder: short sentences, no fluff.',wake:'Voxa',lang:'vi',hands:true},hist:[],dict:[{from:'claude code',to:'Claude Code'},{from:'n eight n',to:'n8n'},{from:'go high level',to:'GoHighLevel'}],snips:[{trigger:'my booking link',text:'You can grab a time that works for you here: https://cal.com/your-link'}]};
let phase='idle',t0=0,rec=null,recP=null;
const errMsg=e=>String(e&&e.message||e).replace(/^Error invoking remote method '[^']+': (Error: )?/,'');

/* ---------- storage (main process writes ~/.voxa, never the API key) ---------- */
let saveT;
function save(){clearTimeout(saveT);saveT=setTimeout(()=>{V&&V.saveState(JSON.stringify(st)).catch(e=>log('save failed: '+errMsg(e)))},250)}
async function load(){let j=null;try{j=await V.loadState()}catch{}
 if(j){try{const o=JSON.parse(j);st={...st,...o,cfg:{...st.cfg,...o.cfg}}}catch{}}}

/* ---------- UI ---------- */
$('#nav').onclick=e=>{const b=e.target.closest('button');if(!b)return;$$('#nav button').forEach(x=>x.setAttribute('aria-current',x===b));$$('.view').forEach(v=>v.classList.toggle('on',v.id==='v-'+b.dataset.v));if(b.dataset.v==='history')renderHist()};
function words(s){return (s.trim().match(/\S+/g)||[]).length}
function weekStart(){const d=new Date();d.setHours(0,0,0,0);d.setDate(d.getDate()-((d.getDay()+6)%7));return d.getTime()}
const LIM={h:1800,d:7200};
function fmtDur(ms){const m=Math.ceil(ms/60000);return m>=60?Math.floor(m/60)+'h '+(m%60)+'m':m+'m'}
function renderUsage(){const now=Date.now();st.use=(st.use||[]).filter(u=>u.t>now-864e5);
 for(const [k,w,id] of [['h',36e5,'uh'],['d',864e5,'ud'],['h',36e5,'sh'],['d',864e5,'sd']]){const a=st.use.filter(u=>u.t>now-w&&(!u.m||u.m===st.cfg.sttModel));const used=a.reduce((x,u)=>x+u.secs,0);const pct=Math.min(100,used/LIM[k]*100);
  const bar=$('#'+id+'Bar');bar.style.width=pct+'%';bar.classList.toggle('hi',pct>=80);
  const fmt=x=>x>=60?(x/60).toFixed(1)+' min':Math.round(x)+' s';
  $('#'+id+'Txt').textContent=fmt(used)+' / '+fmt(LIM[k])+(a.length?' · frees up in '+fmtDur(a[0].t+w-now):'')}}
setInterval(()=>{try{renderUsage()}catch{}},30000);
function renderStats(){renderUsage();renderQuota();
 {const d0=new Date();d0.setHours(0,0,0,0);const td=st.hist.filter(h=>h.t>=d0.getTime()),wk=st.hist.filter(h=>h.t>=weekStart());const mins=a=>{const m=a.reduce((x,h)=>x+h.secs,0)/60;return m<10?m.toFixed(1):Math.round(m)};
  const u=$('#ustats');if(u)u.innerHTML=[[td.length,'dictations today'],[td.reduce((x,h)=>x+h.words,0),'words today'],[mins(td)+' min','talked today'],[wk.reduce((x,h)=>x+h.words,0),'words this week'],[st.hist.reduce((x,h)=>x+h.words,0),'words all time']].map(([a,b])=>`<div><b>${a}</b><span>${b}</span></div>`).join('')}const ws=weekStart(),wk=st.hist.filter(h=>h.t>=ws);const w=wk.reduce((a,h)=>a+h.words,0);
 const tw=st.hist.reduce((a,h)=>a+h.rw,0),ts=st.hist.reduce((a,h)=>a+h.secs,0);
 $('#sWords').textContent=w.toLocaleString();$('#sWpm').textContent=ts>3?Math.round(tw/(ts/60)):0;
 const saved=Math.max(0,st.hist.reduce((a,h)=>a+h.words/40-h.secs/60,0));$('#sSaved').textContent=saved>=60?(saved/60).toFixed(1)+'h':Math.round(saved)+'m';
 $('#sCount').textContent=st.hist.length}
function when(t){const d=new Date(t);return d.toLocaleDateString(undefined,{month:'short',day:'numeric'})+' · '+d.toLocaleTimeString(undefined,{hour:'numeric',minute:'2-digit'})}
function entryHTML(h){const m=MODES.find(x=>x.id===h.mode);return `<div class="entry"><p>${esc(h.out)}</p><div class="acts"><button data-copy="${h.t}">Copy</button><button data-del="${h.t}" aria-label="Delete">✕</button></div><div class="meta">${esc(when(h.t))} · ${esc(m?m.n:h.mode)} · ${h.words} words · ${h.secs.toFixed(1)}s</div></div>`}
function renderRecent(){const r=st.hist.slice(0,4);$('#recent').innerHTML=r.length?r.map(entryHTML).join(''):'<div class="empty">Nothing yet. Your first dictation shows up here.</div>';renderStats()}
function renderHist(){const q=$('#q').value.toLowerCase();const r=st.hist.filter(h=>!q||h.out.toLowerCase().includes(q)||h.raw.toLowerCase().includes(q));$('#hist').innerHTML=r.length?r.map(entryHTML).join(''):'<div class="empty">'+(q?'No matches.':'No history yet.')+'</div>'}
$('#q').oninput=renderHist;
document.addEventListener('click',async e=>{const c=e.target.closest('[data-copy]'),d=e.target.closest('[data-del]');
 if(c){const h=st.hist.find(x=>x.t==c.dataset.copy);try{await navigator.clipboard.writeText(h.out);c.textContent='Copied'}catch{c.textContent='Select & copy'}setTimeout(()=>c.textContent='Copy',1400)}
 if(d){st.hist=st.hist.filter(x=>x.t!=d.dataset.del);save();renderRecent();renderHist()}});
function renderChips(){$('#chips').innerHTML=MODES.map(m=>`<button class="chip" data-mode="${m.id}" aria-pressed="${st.cfg.mode===m.id}">${m.n}</button>`).join('');
 $('#modes').innerHTML=MODES.map(m=>`<button class="mode" data-mode="${m.id}" aria-pressed="${st.cfg.mode===m.id}"><b>${m.n}</b><span>${m.d}</span></button>`).join('')}
document.addEventListener('click',e=>{const b=e.target.closest('[data-mode]');if(!b)return;st.cfg.mode=b.dataset.mode;save();renderChips()});
function renderRows(){
 $('#dictRows').innerHTML=st.dict.map((d,i)=>`<div class="row"><input value="${esc(d.from)}" data-d="${i}" data-k="from"><input value="${esc(d.to)}" data-d="${i}" data-k="to"><button data-dx="${i}">Remove</button></div>`).join('')||'<div class="empty">No words yet.</div>';
 $('#snipRows').innerHTML=st.snips.map((d,i)=>`<div class="row"><input value="${esc(d.trigger)}" data-s="${i}" data-k="trigger"><input value="${esc(d.text)}" data-s="${i}" data-k="text"><button data-sx="${i}">Remove</button></div>`).join('')||'<div class="empty">No snippets yet.</div>'}
document.addEventListener('change',e=>{const t=e.target;if(t.dataset.d){st.dict[t.dataset.d][t.dataset.k]=t.value;save()}if(t.dataset.s){st.snips[t.dataset.s][t.dataset.k]=t.value;save()}});
document.addEventListener('click',e=>{const a=e.target.closest('[data-dx]'),b=e.target.closest('[data-sx]');if(a){st.dict.splice(+a.dataset.dx,1);save();renderRows()}if(b){st.snips.splice(+b.dataset.sx,1);save();renderRows()}});
$('#dictAdd').onsubmit=e=>{e.preventDefault();st.dict.unshift({from:$('#dFrom').value.trim(),to:$('#dTo').value.trim()});$('#dFrom').value=$('#dTo').value='';save();renderRows()};
$('#snipAdd').onsubmit=e=>{e.preventDefault();st.snips.unshift({trigger:$('#sTrig').value.trim(),text:$('#sText').value});$('#sTrig').value=$('#sText').value='';save();renderRows()};
const TXT=['engine','sttModel','localBin','localModel','lang','wake'];
function bindSettings(){const c=st.cfg;
 for(const k of TXT)$('#'+k).value=c[k];
 $('#groqKey').value='';$('#groqKey').placeholder=hasKey?'Paste a new key to replace the saved one':'gsk_…';
 $('#keyState').innerHTML=hasKey?`<span style="color:#ff2e93">✓ Saved in your keychain: <code>${esc(keyHint||'gsk_…')}</code></span><button type="button" id="keyDel" style="min-height:30px;font-size:13px">Remove key</button>`:'<span class="mute">No key saved yet. Paste it above, it saves on its own.</span>';
 $('#keyDel')&&($('#keyDel').onclick=()=>saveKey(''));
 $('#customTxt').value=c.custom;$('#autoPaste').checked=c.autoPaste;$('#aiClean').checked=c.aiClean;$('#notify').checked=c.notify;$('#hands').checked=c.hands!==false;$('#localFallback').checked=c.localFallback!==false;$('#wakeEx').textContent=c.wake;
 for(const k of TXT)$('#'+k).onchange=()=>{c[k]=$('#'+k).value.trim();save();$('#wakeEx').textContent=c.wake;status();renderUsage()};
 $('#groqKey').oninput=()=>{clearTimeout(keyT);keyT=setTimeout(()=>{const v=$('#groqKey').value.trim();if(/^gsk_[A-Za-z0-9]{40,}$/.test(v))saveKey(v)},500)};
 $('#groqKey').onchange=()=>{clearTimeout(keyT);const v=$('#groqKey').value.trim();if(v)saveKey(v)};
 $('#customTxt').onchange=()=>{c.custom=$('#customTxt').value;save()};
 for(const k of ['autoPaste','aiClean','notify','localFallback'])$('#'+k).onchange=()=>{c[k]=$('#'+k).checked;save()};
 $('#hands').onchange=()=>{c.hands=$('#hands').checked;save()};
 $('#micSel').onchange=()=>{c.mic=$('#micSel').value;save()};$('#micRef').onclick=()=>refreshMics();renderMics()}

let keyT;
async function refreshKey(){try{hasKey=await V.hasKey();keyHint=hasKey?(await V.keyHint())||'':''}catch(e){hasKey=false;log('keychain: '+errMsg(e))}}
async function saveKey(v){$('#groqKey').value='';
 try{await V.setKey(v);await refreshKey();toast(v?(hasKey?'Groq key saved to your keychain.':'Could not read the key back from the keychain.'):'Groq key removed.')}catch(e){toast(errMsg(e))}bindSettings();status()}
/* ---------- status / banner ---------- */
function status(){const c=st.cfg;let ok=false,lbl='';
 if(!V){lbl='Open Voxa as an app'}
 else if(c.engine==='groq'){ok=hasKey;lbl=ok?'Groq Whisper':'Add a Groq key'}
 else{ok=!!(c.localBin&&c.localModel);lbl='Local Whisper'}
 engineOk=ok;$('#engDot').classList.toggle('on',ok);$('#engLbl').textContent=lbl;
 $('#keyLbl').textContent=hookOn?'Hold '+st.cfg.holdKeys.map(keyName).join(' + '):plat==='darwin'&&!trustedAx?'Talk key needs Accessibility':'Key listener not running';
 banner()}
function banner(){const b=$('#banner'),c=st.cfg;let h='';
 if(V&&plat==='darwin'&&!hookOn){h=`<div class="banner"><p><b>Allow Accessibility.</b> Voxa needs it to hear your talk key in any app and to paste at your cursor. Turn on Voxa (or your terminal app while running from source) in System Settings → Privacy &amp; Security → Accessibility.</p><button id="bAx">Allow access</button></div>`}
 else if(!engineOk&&c.engine==='groq'){h=`<div class="banner"><p><b>Add your free Groq key</b> to turn on fast cloud transcription, or switch to Local Whisper in Settings.</p><button id="bSet">Open Settings</button></div>`}
 b.innerHTML=h;
 $('#bAx')&&($('#bAx').onclick=askAx);
 $('#bSet')&&($('#bSet').onclick=()=>$('[data-v=settings]').click())}
function toast(m){log(m);setState(phase==='idle'?'Ready to listen':$('#state').textContent);$('#live').textContent=m}
function setState(s){$('#state').textContent=s}

/* ---------- waveform ---------- */
const cv=$('#wave');let an=null,raf=0;
function draw(){const W=cv.clientWidth,H=cv.clientHeight,dpr=devicePixelRatio||1;cv.width=W*dpr;cv.height=H*dpr;const g=cv.getContext('2d');g.scale(dpr,dpr);g.clearRect(0,0,W,H);
 const n=Math.max(16,Math.floor(W/7));let data=null;if(an){data=new Uint8Array(an.fftSize);an.getByteTimeDomainData(data)}
 for(let i=0;i<n;i++){let v=.04;if(data){let s=0;const a=Math.floor(i*data.length/n),z=Math.floor((i+1)*data.length/n);for(let j=a;j<z;j++)s=Math.max(s,Math.abs(data[j]-128)/128);v=Math.max(.04,Math.min(1,s*2.4))}
  else if(phase==='rec'&&LV.length){v=Math.max(.04,Math.min(1,Math.sqrt(LV[Math.max(0,LV.length-n+i)]||0)*1.6))}else if(phase==='rec'){v=.12+.35*Math.abs(Math.sin(Date.now()/180+i*.6))}else if(phase==='busy'){v=.08+.1*Math.abs(Math.sin(Date.now()/300-i*.3))}
  const h=v*H;g.fillStyle=phase==='rec'?'#ff2e93':phase==='busy'?'#ff8cc6':'#5a3d4d';g.fillRect(i*7,(H-h)/2,4,h)}
 if(phase!=='idle')raf=requestAnimationFrame(draw)}
new ResizeObserver(()=>{if(phase==='idle')draw()}).observe(cv);

/* ---------- recording (mic → 16 kHz WAV) ---------- */
const LOG=[];function log(m){LOG.unshift(new Date().toLocaleTimeString()+'  '+String(m).trim());LOG.length=Math.min(LOG.length,40);const d=$('#dbg');if(d)d.textContent=LOG.join('\n')}
const KN={BracketLeft:'[',BracketRight:']',Semicolon:';',Quote:"'",Comma:',',Period:'.',Slash:'/',Backslash:'\\',Minus:'-',Equal:'=',Backquote:'`'};
function keyName(c){const m=/^(Control|Alt|Shift|Meta)(Left|Right)$/.exec(c);if(m)return m[2]+' '+(m[1]==='Meta'?(plat==='darwin'?'Cmd':'Win'):m[1]==='Control'?'Ctrl':m[1]==='Alt'&&plat==='darwin'?'Option':m[1]);return KN[c]||c.replace(/^(Key|Digit)/,'')}
function showKey(){const b=$('#keyCap');if(b)b.textContent=st.cfg.holdKeys.map(keyName).join(' + ')}
const isModCode=c=>/^(Control|Alt|Shift|Meta)(Left|Right)$/.test(c);
const OKC=/^((Control|Alt|Shift|Meta)(Left|Right)|Key[A-Z]|Digit\d|Numpad\d|F([1-9]|1\d|20)|Space|Tab|Backquote|BracketLeft|BracketRight|Backslash|Semicolon|Quote|Comma|Period|Slash|Minus|Equal|Insert|Delete|Home|End|PageUp|PageDown|Arrow(Up|Down|Left|Right)|Numpad(Multiply|Add|Subtract|Decimal|Divide))$/;
$('#keyCap').onclick=()=>{V&&V.setHoldKeys([]);
 const b=$('#keyCap'),down=new Set();b.textContent='Press your key now…';b.focus();let done=false;
 const end=ok=>{if(done)return;done=true;removeEventListener('keydown',onD,true);removeEventListener('keyup',onU,true);
  if(ok){const ks=[...down].filter(k=>OKC.test(k)).slice(0,3);if(ks.length){st.cfg.holdKeys=ks;save();log('talk key set to '+ks.join(' + '))}else toast("That key can't be used. Try another.")}
  applyHoldKeys();showKey();status()};
 const onD=e=>{e.preventDefault();e.stopPropagation();if(e.repeat)return;if(e.code==='Escape'){down.clear();return end(false)}
  down.add(e.code);b.textContent=[...down].map(keyName).join(' + ');if(!isModCode(e.code))setTimeout(()=>end(true),120)};
 const onU=e=>{e.preventDefault();e.stopPropagation();if(down.size&&[...down].every(isModCode))end(true)};
 addEventListener('keydown',onD,true);addEventListener('keyup',onU,true)};

async function applyHoldKeys(){if(!V)return;const n=await V.setHoldKeys(st.cfg.holdKeys).catch(()=>0);
 if(!n){toast("That talk key can't be used here. Click the Talk key box and pick another (Ctrl + Option works well).");$('#keyLbl').textContent='No talk key set'}}
/* hold to talk; double-tap locks recording on (hands-free), one more tap stops */
let holdT=0,holdRec=false,locked=false,stopNext=false,tapT=null;
function resetHold(){holdRec=false;locked=false;stopNext=false;if(tapT){clearTimeout(tapT);tapT=null}}
function onHold(v){const now=performance.now();
 if(v==='down'){
  if(tapT){clearTimeout(tapT);tapT=null;locked=true;$('#live').textContent='Hands-free on. Tap your talk key to finish.';log('hands-free locked');return}
  if(locked){stopNext=true;return}
  if(phase!=='idle')return;
  holdRec=true;holdT=now;log('key down');start();return}
 if(locked){if(stopNext){resetHold();stop()}return}
 if(!holdRec)return;
 const held=now-holdT;
 if(held<300&&st.cfg.hands!==false){tapT=setTimeout(()=>{tapT=null;holdRec=false;stop(true)},450);return}
 holdRec=false;log('key released');stop(held<300)}
setInterval(()=>{if(phase==='rec'&&performance.now()-t0>10*60e3){resetHold();stop()}},5000);

let mics=[];
async function refreshMics(){try{mics=(await V.mics()).map(n=>({id:n,n}))}catch{}renderMics()}
function renderMics(){const sel=$('#micSel');if(!sel)return;const cur=st.cfg.mic||'';let h='<option value="">System default</option>'+mics.map(m=>`<option value="${esc(m.id)}">${esc(m.n)}</option>`).join('');if(cur&&!mics.some(m=>m.id===cur))h+=`<option value="${esc(cur)}">Saved microphone (not connected)</option>`;sel.innerHTML=h;sel.value=cur}
const LV=[];
async function webMic(){await V.recStart(st.cfg.mic||null);LV.length=0;
 return {stop:async()=>{const r=await V.recStop();LV.length=0;return {secs:r.secs}}}}

async function transcribe(w){const c=st.cfg,hint=st.dict.map(d=>d.to).filter(Boolean).join(', ').slice(0,400);
 const r=await V.transcribe({engine:c.engine,lang:c.lang,prompt:hint,model:c.sttModel,localFallback:c.localFallback!==false,localBin:c.localBin,localModel:c.localModel});
 if(r.quota){st.quota=st.quota||{};for(const [m,q] of Object.entries(r.quota))if(q&&q.remaining!=null)st.quota[m]={...q,t:Date.now()};renderQuota()}
 if(r.error){if(r.code==='QUOTA')throw new Error('Groq daily limit reached on both models. Set up Local Whisper in Settings to keep going.');throw new Error(r.error)}
 if(r.note)log('switched to Local Whisper: '+r.note);
 if(r.engine==='groq'&&r.model!==c.sttModel)log('used '+r.model+' because '+c.sttModel+' hit its limit');
 return r}

/* ---------- start / stop ---------- */
async function toggle(){if(phase==='busy')return;if(phase==='rec'){resetHold();return stop()}return start()}
async function start(){
 if(!engineOk){$('[data-v=settings]').click();toast('Finish engine setup first.');resetHold();return}
 phase='rec';t0=performance.now();ui();recP=webMic();
 try{rec=await recP;draw()}catch(e){recP=null;resetHold();phase='idle';ui();toast('Microphone unavailable: '+e.message)}}
async function stop(quiet){if(phase!=='rec')return;phase='busy';ui();
 try{const r=rec||await recP;rec=null;recP=null;const w=await r.stop();const secs=w.secs;
  if(secs<.4){phase='idle';ui();if(!quiet)toast('Too short — hold on a moment longer.');return}
  setState('Transcribing…');const t1=performance.now();const res=await transcribe(w);log('heard in '+Math.round(performance.now()-t1)+' ms ('+(res.model||res.engine)+'): '+res.text);
  if(!res.text){phase='idle';ui();toast('Heard nothing. Check your microphone.');return}
  await finish(res.text,secs,t1,res)}
 catch(e){console.error(e);rec=null;recP=null;phase='idle';ui();toast('Something went wrong: '+errMsg(e))}}

/* ---------- processing ---------- */
const FILL=/\b(um+|uh+|erm|uhm|you know|i mean|sort of|kind of)\b[,.]?\s*/gi;
// word boundaries that understand Vietnamese letters (\b only knows ASCII)
const B0='(?<![\\p{L}\\p{N}_])',B1='(?![\\p{L}\\p{N}_])',reEsc=x=>x.replace(/[.*+?^${}()|[\]\\]/g,'\\$&');
function applyDict(s){for(const d of st.dict){if(!d.from)continue;s=s.replace(new RegExp(B0+reEsc(d.from)+B1,'giu'),d.to)}return s}
function applySnips(s){for(const n of st.snips){if(!n.trigger)continue;const re=new RegExp(B0+reEsc(n.trigger)+B1+'[.!]?','giu');s=s.replace(re,n.text)}return s}
function basic(s){s=s.replace(FILL,'').replace(/\s+([,.!?])/g,'$1').replace(/\s{2,}/g,' ').trim();if(!s)return s;s=s[0].toUpperCase()+s.slice(1);if(!/[.!?]$/.test(s))s+='.';return s}
const fails={};
async function ai(prompt,big){const k=big?'big':'small';
 if(st.cfg.engine!=='groq'||!hasKey||(fails[k]||0)>=3)return null;
 const r=await V.chat(prompt,big).catch(e=>({error:errMsg(e)}));
 if(r.text){fails[k]=0;return r.text}
 fails[k]=(fails[k]||0)+1;log('clean-up failed: '+r.error);return null}
const LANGRULE='Write the result in the same language the speaker used and never translate it. Vietnamese stays Vietnamese with correct diacritics. Keep English technical terms, names and code exactly as spoken.';
const SMART='Also: if the speaker corrects themselves ("actually", "I mean", "no wait", "scratch that"), keep only the corrected version. If they list things with number or sequence words ("one … two …", "first … second …"), format them as a numbered list with one item per line. Keep the tokens [[NL]] and [[NP]] exactly as written.';
const NEEDAI=/\b(actually|i mean|no wait|scratch that|rather)\b|\b(one|first)\b.*\b(two|second)\b/i;
function voiceCmds(s){let enter=false;
 s=s.replace(/[\s,.]*\b(press|hit)\s+enter\b[\s.!]*$/i,()=>{enter=true;return ''});
 s=s.replace(/[\s,.]*\bnew\s+paragraph\b[\s,.]*/gi,' [[NP]] ').replace(/[\s,.]*\b(new\s+line|next\s+line)\b[\s,.]*/gi,' [[NL]] ');
 return {s:s.trim(),enter}}
function fixTokens(s){return s.replace(/\s*\[\[NP\]\]\s*/g,'\n\n').replace(/\s*\[\[NL\]\]\s*/g,'\n').replace(/(\n)([a-z])/g,(m,a,b)=>a+b.toUpperCase()).trim()}
async function finish(raw,secs,t1,meta){const c=st.cfg;let out;const tf=performance.now();let enter=false,trail='';
 const wk=new RegExp('^\\s*(hey|ok|okay)[,]?\\s+'+reEsc(c.wake.trim())+'[,.!]?\\s*','iu');
 if(wk.test(raw)){const ins=raw.replace(wk,'');setState('Thinking…');const sel=await V.selection().catch(()=>'');
  out=await ai(sel?`You are a writing assistant inside a dictation app. Apply this spoken instruction to the selected text and return ONLY the rewritten text, nothing else. Keep the language of the selected text unless the instruction asks for another language.\nInstruction: ${ins}\nSelected text:\n"""${sel}"""`:`You are a writing assistant inside a dictation app. Do what this spoken instruction asks and return ONLY the text to insert at the cursor, nothing else (no preamble, no quotes). Write in the language of the instruction unless it asks for another.\nInstruction: ${ins}`,true);
  if(out==null){phase='idle';ui();toast(c.engine==='groq'?'Command Mode could not reach Groq. Check your key and try again.':'Command Mode needs the Groq engine. Pick it in Settings.');return}}
 else{const vc=voiceCmds(raw);enter=vc.enter;let s=applySnips(applyDict(vc.s));s=s.replace(/(\[\[N[PL]\]\]\s*)+$/,m=>{trail=m.includes('NP')?'\n\n':'\n';return ''});const m=MODES.find(x=>x.id===c.mode);
  if(c.mode==='raw'||!c.aiClean||(c.mode==='clean'&&words(s)<7&&!NEEDAI.test(s)))out=c.mode==='raw'?s:basic(s);
  else{setState('Polishing…');const instr=c.mode==='custom'?c.custom:m.p;const terms=st.dict.map(d=>d.to).join(', ');
   out=await ai(`${instr}\nSpell these terms exactly: ${terms||'(none)'}.\nKeep any URLs or snippet text exactly as written. ${SMART} ${LANGRULE}\nReturn ONLY the final text with no preamble, quotes or explanation.\nDictated text:\n"""${s}"""`,c.mode==='email'||c.mode==='custom');
   if(out==null)out=basic(s);out=applyDict(out)}out=fixTokens(out)+trail}
 const h={t:Date.now(),raw,out,words:words(out),rw:words(raw),secs,mode:c.mode};st.hist.unshift(h);st.hist=st.hist.slice(0,500);if(meta&&meta.engine==='groq'){(st.use=st.use||[]).push({t:h.t,secs:Math.max(10,secs),m:meta.model});st.use.sort((a,b)=>a.t-b.t)}save();renderRecent();
 if(c.autoPaste){setState('Pasting…');const tp=performance.now();const ok=await paste(out,enter);log('cleanup '+Math.round(tp-tf)+' ms, paste '+Math.round(performance.now()-tp)+' ms'+(t1?', total '+Math.round(performance.now()-t1)+' ms':''));if(c.notify&&ok)V.notify('Pasted '+h.words+' words').catch(()=>{})}
 phase='idle';ui();$('#live').textContent=out}
async function paste(text,enter){const r=await V.paste(text,!!enter).catch(e=>({error:errMsg(e)}));
 if(r.ok){log('pasted '+text.length+' chars');return true}
 toast('Copied to history, but paste failed: '+String(r.error).slice(0,160));return false}
function ui(){const t=$('#talk');t.classList.toggle('rec',phase==='rec');t.classList.toggle('busy',phase==='busy');t.setAttribute('aria-label',phase==='rec'?'Stop dictation':'Start dictation');
 setState(phase==='rec'?'Listening…':phase==='busy'?'Working…':'Ready to listen');if(phase==='rec')$('#live').textContent=locked?'Hands-free on. Tap your talk key to finish.':'Keep holding while you talk. Let go to paste.';
 cancelAnimationFrame(raf);draw();V&&V.tray(phase).catch(()=>{})}
$('#talk').onclick=()=>toggle();
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&phase==='rec'&&rec){rec.stop();rec=null;recP=null;resetHold();phase='idle';ui();toast('Cancelled.')}});

/* ---------- desktop wiring ---------- */
function renderQuota(){const q=st.quota||{},day=864e5,now=Date.now();
 const parts=['whisper-large-v3','whisper-large-v3-turbo'].filter(m=>q[m]&&now-q[m].t<day).map(m=>m.replace('whisper-','')+': '+q[m].remaining+'/'+(q[m].limit||100)+' requests left');
 $$('.quotaTxt').forEach(e=>e.textContent=parts.length?'Groq today · '+parts.join(' · '):'')}
async function refreshEnv(){try{const e=await V.env();plat=e.platform;dir=e.dir;hookOn=e.hook;trustedAx=e.trusted;secure=e.secure;
 $('#dirLbl').textContent='Data folder: '+dir;
 $('#permBtn').hidden=plat!=='darwin'||hookOn;
 $('#perms').innerHTML=[['Talk key listener',hookOn?'on':e.hookLib?'off':'missing'],...(plat==='darwin'?[['Accessibility',trustedAx?'granted':'needed']]:[]),['Key storage',secure?'OS keychain':'unavailable']].map(([a,b])=>`<span>${esc(a)}: ${esc(b)}</span>`).join('')}
 catch(e){log('env: '+errMsg(e))}}
async function askAx(){try{await V.requestAccessibility()}catch(e){toast(errMsg(e))}setTimeout(async()=>{await refreshEnv();status()},1500)}
$('#permBtn').onclick=askAx;
$('#openDir').onclick=()=>V.openDir().catch(e=>toast(errMsg(e)));
$('#testPaste').onclick=()=>{toast('Click into another app — pasting in 3 seconds…');setTimeout(()=>paste('Hello from Voxa 👋'),3000)};

(async()=>{bindSettings();showKey();renderChips();renderRows();renderRecent();draw();status();
 if(!V)return;
 await load();await refreshEnv();await refreshKey();
 bindSettings();showKey();renderChips();renderRows();renderRecent();renderQuota();
 await applyHoldKeys();
 V.onHold(onHold);V.onLevel(l=>{LV.push(+l||0);if(LV.length>200)LV.splice(0,LV.length-200)});V.onHook(async()=>{await refreshEnv();status()});
 refreshMics();
 status()})();
}

