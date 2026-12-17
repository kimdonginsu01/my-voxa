// Drives the real ui/index.html + bridge.js + renderer.js against a fake Tauri backend.
import { test, after } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { JSDOM } from 'jsdom';

const ui = new URL('../ui/', import.meta.url);
const read = f => readFileSync(new URL(f, ui), 'utf8');
const tick = (ms = 15) => new Promise(r => setTimeout(r, ms));
const opened = [];
const plain = o => JSON.parse(JSON.stringify(o)); // objects from the jsdom realm
after(() => opened.forEach(w => w.close()));

async function boot(over = {}) {
  const html = read('index.html').replace(/<script src="[^"]+"><\/script>/g, '');
  const dom = new JSDOM(html, { runScripts: 'outside-only', pretendToBeVisual: true });
  const w = dom.window;
  opened.push(w);
  let clock = 1000;
  Object.defineProperty(w.performance, 'now', { value: () => clock });
  w.HTMLCanvasElement.prototype.getContext = () => new Proxy({}, { get: () => () => {} });
  w.ResizeObserver = class { observe() {} };
  w.requestAnimationFrame = () => 0;
  w.cancelAnimationFrame = () => {};
  const calls = [], listeners = {};
  const replies = {
    state_load: null, key_has: true, hold_set: 2, mics: ['MacBook Pro Microphone'],
    env: { platform: 'darwin', dir: '/Users/x/.voxa', hook: true, trusted: true, secure: true, hookLib: true },
    rec_stop: { secs: 2.5 },
    stt: { text: 'ờ thì gửi cái này cho anh Long trước 3 giờ chiều nhé', model: 'whisper-large-v3', engine: 'groq', quota: { 'whisper-large-v3': { remaining: 42, limit: 100 } } },
    chat: { text: 'Gửi cái này cho anh Long trước 3 giờ chiều nhé.' },
    paste: { ok: true }, key_set: true, key_hint: 'gsk_…0123',
    ...over
  };
  w.__TAURI__ = {
    core: { invoke: async (cmd, args) => { calls.push([cmd, args]); const r = replies[cmd]; return typeof r === 'function' ? r(args) : r; } },
    event: { listen: async (ev, f) => { listeners[ev] = f; return () => {}; } }
  };
  w.eval(read('bridge.js'));
  w.eval(read('renderer.js'));
  await tick(50);
  const emit = (ev, payload) => listeners[ev]({ payload });
  const named = n => calls.filter(c => c[0] === n);
  return { w, $: s => w.document.querySelector(s), calls, named, emit, setClock: t => { clock = t; } };
}

test('boot registers the talk key and shows the engine as ready', async () => {
  const t = await boot();
  assert.deepEqual(plain(t.named('hold_set').at(-1)[1]), { codes: ['ControlLeft', 'AltLeft'] });
  assert.equal(t.$('#engLbl').textContent, 'Groq Whisper');
  assert.match(t.$('#keyLbl').textContent, /Hold Left Ctrl \+ Left Option/);
  assert.equal(t.$('#lang').value, 'vi');
  assert.equal(t.$('#sttModel').value, 'whisper-large-v3');
  assert.ok(t.$('#lang option[value=vi]'), 'Vietnamese is offered');
});

test('hold, speak, release: records, transcribes in Vietnamese, cleans up without translating, pastes', async () => {
  const t = await boot();
  t.emit('hold', 'down'); await tick();
  assert.equal(t.named('rec_start').length, 1);
  t.setClock(3000); t.emit('hold', 'up'); await tick(60);
  assert.equal(t.named('rec_stop').length, 1);
  const opts = t.named('stt')[0][1].opts;
  assert.equal(opts.lang, 'vi');
  assert.equal(opts.model, 'whisper-large-v3');
  assert.equal(opts.engine, 'groq');
  assert.ok(!('wav' in opts) && !('key' in opts), 'no audio bytes or key go through the page');
  const prompt = t.named('chat')[0][1].prompt;
  assert.match(prompt, /never translate/);
  assert.match(prompt, /Vietnamese stays Vietnamese/);
  assert.deepEqual(plain(t.named('paste')[0][1]), { text: 'Gửi cái này cho anh Long trước 3 giờ chiều nhé.', enter: false });
  assert.match(t.$('.quotaTxt').textContent, /large-v3: 42\/100/);
});

test('double-tap locks recording on, next tap stops it', async () => {
  const t = await boot();
  t.emit('hold', 'down'); await tick();
  t.setClock(1100); t.emit('hold', 'up'); await tick();
  t.setClock(1250); t.emit('hold', 'down'); await tick();
  t.setClock(1350); t.emit('hold', 'up'); await tick(500);
  assert.equal(t.named('rec_start').length, 1, 'second tap keeps the same recording');
  assert.equal(t.named('rec_stop').length, 0, 'still recording after the lock tap');
  t.setClock(9000); t.emit('hold', 'down'); await tick();
  t.setClock(9100); t.emit('hold', 'up'); await tick(60);
  assert.equal(t.named('rec_stop').length, 1);
  assert.equal(t.named('stt').length, 1);
});

test('a single short tap is dropped quietly', async () => {
  const t = await boot({ rec_stop: { secs: 0.1 } });
  t.emit('hold', 'down'); await tick();
  t.setClock(1100); t.emit('hold', 'up'); await tick(600);
  assert.equal(t.named('rec_stop').length, 1);
  assert.equal(t.named('stt').length, 0);
  assert.doesNotMatch(t.$('#live').textContent, /Too short/);
});

test('both Groq models out of quota: no paste, tells the user about Local Whisper', async () => {
  const t = await boot({ stt: { error: 'limit', code: 'QUOTA', quota: {} } });
  t.emit('hold', 'down'); await tick();
  t.setClock(4000); t.emit('hold', 'up'); await tick(60);
  assert.equal(t.named('paste').length, 0);
  assert.match(t.$('#live').textContent, /Local Whisper/);
});

test('the API key goes to the keychain command and never into saved state', async () => {
  const t = await boot();
  const k = t.$('#groqKey');
  k.value = 'gsk_abcdefghijklmnopqrstuvwxyz0123';
  k.dispatchEvent(new t.w.Event('change'));
  await tick(400);
  assert.deepEqual(plain(t.named('key_set')[0][1]), { key: 'gsk_abcdefghijklmnopqrstuvwxyz0123' });
  assert.equal(k.value, '', 'field is cleared after saving');
  assert.match(t.$('#keyState').textContent, /Saved in your keychain: gsk_…0123/);
  t.$('#lang').value = 'en'; t.$('#lang').dispatchEvent(new t.w.Event('change')); await tick(400);
  const saved = t.named('state_save').map(c => c[1].json).join('\n');
  assert.ok(saved.length > 0);
  assert.doesNotMatch(saved, /gsk_|groqKey/);
});

test('the page has no direct shell, file or network access', () => {
  const js = read('renderer.js') + read('bridge.js');
  assert.doesNotMatch(js, /childProcess|child_process|require\(|fs\.writeFile|fetch\(|XMLHttpRequest|curl |localStorage/);
});

test('dictionary and snippets match Vietnamese words with diacritics at the edges', async () => {
  const t = await boot({
    state_load: JSON.stringify({ cfg: { aiClean: false, mode: 'raw' }, dict: [{ from: 'đồng ý', to: 'ĐỒNG Ý' }, { from: 'cty', to: 'công ty' }], snips: [{ trigger: 'chữ ký của tôi', text: 'Tuyền – Avada' }] }),
    stt: { text: 'tôi đồng ý với cty cty2 chữ ký của tôi', model: 'whisper-large-v3', engine: 'groq', quota: {} }
  });
  t.emit('hold', 'down'); await tick();
  t.setClock(4000); t.emit('hold', 'up'); await tick(60);
  assert.equal(t.named('paste')[0][1].text, 'tôi ĐỒNG Ý với công ty cty2 Tuyền – Avada');
});

test('a talk key the backend cannot map is reported, not silently shrunk', async () => {
  const t = await boot({ hold_set: 0, state_load: JSON.stringify({ cfg: { holdKeys: ['ControlLeft', 'CapsLock'] } }) });
  assert.match(t.$('#live').textContent, /can't be used/);
});
