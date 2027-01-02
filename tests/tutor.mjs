// Drives the real tutor window through WebView2's debugging port, with its own settings file.
// Needs no keyboard or mouse. Usage: node tests/tutor.mjs [wjump.exe]
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const exe = process.argv[2] ?? 'target/release/wjump.exe';
const dir = mkdtempSync(join(tmpdir(), 'wjump-tutor-'));
const config = join(dir, 'config.ini'), saved = join(dir, 'config.training'), port = 9800 + process.pid % 100;
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function until(check, ms = 5000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(25)) { const v = await check(); if (v) return v; }
  return false;
}
let failed = 0;
const check = (what, ok, detail = '') => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}${ok ? '' : '  ' + detail}`); if (!ok) failed++; };

writeFileSync(config, 'dock = on\nleader = ctrl+k\nkey_snap_left = Z\nlayer = on\nsequence = N | Secret name | ctrl+n\n');
const env = { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, LOCALAPPDATA: dir };
const win = spawn(exe, ['--tutor', '--config', config], { env });
try {
  const page = await until(async () => {
    try { return (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page'); } catch { return null; }
  }, 20000);
  if (!page) throw new Error('tutor window did not open');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise(r => ws.onopen = r);
  let id = 0; const waiting = new Map(), errors = [];
  ws.onmessage = m => { const d = JSON.parse(m.data); if (d.method === 'Runtime.exceptionThrown') errors.push(JSON.stringify(d.params)); waiting.get(d.id)?.(d.result ?? d); };
  const cdp = (method, params = {}) => new Promise((r, no) => { waiting.set(++id, r); setTimeout(() => no(new Error(method + ' got no answer')), 5000).unref(); ws.send(JSON.stringify({ id, method, params })); });
  const js = async expression => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result?.value;
  await cdp('Runtime.enable');
  await cdp('Emulation.setFocusEmulationEnabled', { enabled: true });
  const text = what => js(`document.getElementById('${what}').textContent`);
  const shows = name => until(() => js(`view === '${name}'`));
  const event = (type, code, key, vk, modifiers) => cdp('Input.dispatchKeyEvent', { type, code, key, windowsVirtualKeyCode: vk, modifiers });
  // "Ctrl+K", "Shift+Z", "CapsLock+H"
  const punctuation = { ';': ['Semicolon', 0xBA], "'": ['Quote', 0xDE], '/': ['Slash', 0xBF], '.': ['Period', 0xBE], '`': ['Backquote', 0xC0], '-': ['Minus', 0xBD], '=': ['Equal', 0xBB] };
  async function press(chord) {
    const parts = chord.split('+'), key = parts.pop(), caps = parts.includes('CapsLock');
    const mods = (parts.includes('Alt') ? 1 : 0) | (parts.includes('Ctrl') ? 2 : 0) | (parts.includes('Shift') ? 8 : 0);
    const [code, vk] = punctuation[key] ?? (/^[A-Z]$/.test(key) ? ['Key' + key, key.charCodeAt(0)] : /^\d$/.test(key) ? ['Digit' + key, key.charCodeAt(0)] : { Space: ['Space', 32], Enter: ['Enter', 13], Esc: ['Escape', 27] }[key]);
    if (caps) await event('rawKeyDown', 'CapsLock', 'CapsLock', 20, 0);
    await event('rawKeyDown', code, key, vk, mods);
    await event('keyUp', code, key, vk, mods);
    if (caps) await js('caps = false'); // without letting go, which would switch the real CapsLock
  }
  const steps = () => js(`[...document.querySelectorAll('#steps kbd')].map(k => k.dataset.key ?? k.textContent)`);
  const isShown = () => js(`!document.querySelector('#steps [data-key]')`);
  const turn = () => js(`since`);
  async function answer() {
    const before = await turn();
    for (const s of await steps()) await press(s);
    return until(async () => await js('view') !== 'training' || await turn() !== before);
  }

  check('the list opens', await until(async () => (await text('due')).startsWith('0 of ')), await text('due'));
  check('it has every lesson, and the CapsLock layer when it is on', (await js(`document.querySelectorAll('[data-lesson]').length`)) === 11);
  check('and the topics', (await js(`[...document.querySelectorAll('[data-topic]')].map(b => b.dataset.topic).join()`)) === 'Hotkeys,Leader key,Windows,Desktops,Music and volume,Dock,Control panel,Today,What needs processor and memory,While hints show,List of windows,Choosing text,While scrolling,Grid,Copying a part of the screen,Hints in one part,Mouse mode,Moving a window in steps,CapsLock layer,Your sequences');

  const tips = () => js(`[...document.querySelectorAll('[data-tip]')].map(b => b.dataset.tip).join()`);
  check('tips wait until it is known what is used', (await text('tiplist')).includes('after 10 more') && await tips() === '', await text('tiplist'));
  // All but one are used, so the day does not matter.
  const used = ['record', 'click_back', 'part', 'report', 'switch', 'select', 'back', 'repeat', 'input', 'search', 'palette', 'launch', 'grid', 'code', 'give', 'waiting', 'now', 'taskbar', 'controls', 'today', 'load', 'clipboard', 'cursor', 'several', 'link', 'copy', 'area', 'replace', 'google', 'middle', 'desktops', 'sound', 'notifications', 'history', 'icons', 'jump', 'hover', 'layout', 'mouse'];
  writeFileSync(join(dir, 'config.usage'), used.map(n => `key_${n} 1\n`).join('') + 'hotkey key_hints 1\n');
  await js(`home()`);
  check('tips are about commands that are not used', await until(async () => await tips() === 'scroll_hotkey,Windows,key_drag'), await tips());
  check('with their keys', (await text('tiplist')).includes('Ctrl+K Shift+D'), await text('tiplist'));
  await js(`document.querySelector('[data-tip=key_drag]').click()`);
  check('a tip can be trained at once', await shows('training') && (await steps()).join() === 'Ctrl+K,Shift+D', (await steps()).join());
  await press('Esc');
  await shows('home');

  await js(`document.getElementById('all').click()`);
  check('training starts with a new key that is shown', await shows('training') && await isShown());
  check('with the keys that are set', (await steps()).join() === 'Ctrl+;', (await steps()).join());
  await press('Ctrl+J');
  check('wrong keys are named', await until(async () => (await text('said')).startsWith('Not Ctrl+J')), await text('said'));
  const asked = []; let sawHidden = false, turns = 0;
  while (await js('view') === 'training' && turns++ < 30) {
    asked.push(await text('what')); sawHidden ||= !await isShown();
    if (!await answer()) throw new Error('no next question after ' + asked.at(-1));
  }
  check('a round of new keys asks each three times', asked.length === 12 && new Set(asked).size === 4, asked.join());
  check('later without showing them', sawHidden);
  check('it ends with a summary', await shows('end') && (await js(`document.querySelectorAll('#table tr').length`)) === 4 && await text('result') === 'No mistakes', await text('result'));
  check('progress is saved', existsSync(saved) && readFileSync(saved, 'utf8').split('\n').filter(l => /^card \S+ 1 /.test(l)).length === 4);

  const train = async name => { await js(`home()`); await shows('home'); await until(() => js(`!!document.querySelector('[data-topic]')`)); await js(`[...document.querySelectorAll('[data-topic]')].find(b => b.dataset.topic === '${name}').click()`); await shows('training'); await until(() => text('topic').then(t => t === name)); };
  await train('Windows');
  check('one topic can be trained alone', (await steps()).join() === 'Ctrl+K,W,H', (await steps()).join());
  await press('Ctrl+K');
  check('each right key is marked', await until(() => js(`document.querySelectorAll('#steps .ok').length === 1`)));
  await press('Esc');
  check('Esc stops', await shows('home'));
  await train('CapsLock layer');
  check('the CapsLock layer is trained', (await steps()).join() === 'CapsLock+H' && await answer() && (await text('said')) !== '' && !(await text('said')).startsWith('Not'), await text('said'));
  await press('Esc');
  await train('Your sequences');
  check('own sequences are asked by name', await text('what') === 'Secret name' && (await steps()).join() === 'Ctrl+K,Shift+N');
  while (await js('view') === 'training') await answer();
  check('but the name is not saved', readFileSync(saved, 'utf8').includes('own_N') && !readFileSync(saved, 'utf8').includes('Secret'));

  // What wJump would do is done here by the page itself.
  const begin = async name => { await js(`home()`); await until(() => js(`!!document.querySelector('[data-lesson=${name}]')`)); await js(`document.querySelector('[data-lesson=${name}]').click()`); await shows('lesson'); };
  const next = () => until(() => js(`at > ${before} || view === 'home'`)); let before = 0;
  const does = async (what, code) => { before = await js('at'); await js(code); check(what, await next(), await text('task')); };
  const button = name => `[...document.querySelectorAll('#scene button')].find(b => b.textContent === '${name}')`;
  const fire = (name, type) => `${button(name)}.dispatchEvent(new MouseEvent('${type}', { bubbles: true }))`;
  await begin('hints');
  check('a lesson names the keys that are set', (await text('task')).startsWith('Press Ctrl+;'), await text('task'));
  await js(`${button('Not this')}.click()`);
  check('a wrong click is explained', (await text('task')).includes('That was "Not this"'));
  await does('lesson: click', `${button('Click me')}.click()`);
  await does('lesson: right-click', fire('Report', 'contextmenu'));
  await does('lesson: double-click', fire('Music', 'dblclick'));
  await does('lesson: drag', fire('Box', 'mousedown') + ';' + fire('Basket', 'mouseup'));
  check('a finished lesson is remembered', await until(() => js(`done.includes('hints') && view === 'home'`)) && readFileSync(saved, 'utf8').includes('lesson hints'));
  await begin('names');
  await does('lesson: by name', `${button('Save draft')}.click()`);
  await does('lesson: letters left out', `${button('Replace')}.click()`);
  await does('lesson: repeat', `for (let i = 0; i < 4; i++) ${button('+ 1')}.click()`);
  await does('lesson: several', `document.querySelectorAll('#scene button').forEach(b => b.click())`);
  await begin('text');
  await does('lesson: text field', `{ const c = document.getElementById('city'); c.value = 'x'; c.dispatchEvent(new Event('input', { bubbles: true })) }`);
  await does('lesson: copy', `getSelection().selectAllChildren(document.querySelectorAll('.text p')[1]); document.querySelector('.text').dispatchEvent(new Event('copy', { bubbles: true }))`);
  await does('lesson: cursor', `{ const t = document.querySelector('#scene textarea'); t.focus(); t.setSelectionRange(40, 40) }`);
  await does('lesson: replace', `{ const t = document.querySelector('#scene textarea'); t.value = 'Our meeting is on Monday at noon'; t.dispatchEvent(new Event('input', { bubbles: true })) }`);
  await begin('scroll');
  await does('lesson: scroll', `document.querySelector('.list').scrollTop = 1e6`);
  const onStar = `{ const r = document.querySelector('.sky i').getBoundingClientRect(); document.querySelector('.sky').dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: r.left + 20, clientY: r.top + 20 })) }`;
  await does('lesson: grid', onStar); await does('lesson: mouse', onStar);
  await begin('windows');
  check('keys that were changed are named', (await text('task')).includes('Ctrl+K W Shift+Z'), await text('task'));
  check('there is a lesson for the dock if it is on', await js(`LESSONS.find(l => l.id === 'dock').steps.filter(usable).length === 4`));
  await does('a step can be skipped', `document.getElementById('skip').click()`);
  await begin('items');
  await does('lesson: key of its own', `${button('Daily report')}.click()`);
  const pasteIt = value => `{ const i = document.querySelector('#scene input'); i.value = '${value}'; i.dispatchEvent(new Event('input', { bubbles: true })) }`;
  await js(pasteIt('something else'));
  check('a wrong copy is explained', (await text('task')).includes('something else'));
  await does('lesson: copy an item', pasteIt('Order 4711'));
  await does('lesson: copy a link', pasteIt('https://example.com/wjump'));
  await does('lesson: middle-click', `${button('News')}.dispatchEvent(new MouseEvent('auxclick', { bubbles: true, button: 1 }))`);
  await does('lesson: hints in one part', `${button('Room 90')}.click()`);
  await js(`document.querySelector('#scene textarea').dispatchEvent(new Event('input', { bubbles: true }))`);
  check('going on before the click is not enough', (await text('task')).includes('Pause the music'));
  await does('lesson: click and come back', `${button('Pause')}.click(); document.querySelector('#scene textarea').dispatchEvent(new Event('input', { bubbles: true }))`);
  check('a button is hidden until the mouse is there', await js(`getComputedStyle(document.getElementById('shown')).visibility`) === 'hidden');
  await does('lesson: hints after hover', `${button('Edit')}.click()`);
  await does('lesson: read the screen', `{ const r = document.querySelector('canvas').getBoundingClientRect(); document.querySelector('canvas').dispatchEvent(new MouseEvent('click', { bubbles: true, clientX: r.left + 300, clientY: r.top + 155 })) }`);
  await does('lesson: copy a part of the screen', pasteIt('Blue  elephant'));
  await does('lesson: color', pasteIt('#3366CC'));
  await does('lesson: today', `document.querySelector('#scene textarea').dispatchEvent(new Event('input', { bubbles: true }))`);
  await does('lesson: volume', `dispatchEvent(new KeyboardEvent('keydown', { key: 'AudioVolumeUp' }))`);
  await does('lesson: control panel', `dispatchEvent(new Event('theme')); dispatchEvent(new Event('theme'))`);
  await begin('dock');
  await does('lesson: go to a window on the dock', `dispatchEvent(new Event('blur')); dispatchEvent(new Event('focus'))`);
  await does('lesson: menu on the dock', `dispatchEvent(new CustomEvent('practice', { detail: 'closed' }))`);
  await does('lesson: an app that wants you', `dispatchEvent(new Event('blur'))`);
  await does('lesson: the status', pasteIt('482913'));
  await begin('arrange');
  const move = (...place) => `dispatchEvent(new CustomEvent('placed', { detail: [${place}] })); where = [${place}];`;
  await does('lesson: quarter', move(0, 0, 500, 500, 0));
  await js(move(0, 0, 500, 500, 0)); // from here
  await does('lesson: steps', move(20, 0, 520, 500, 0));
  if (await js('!!has.other_screen')) await does('lesson: other screen', move(0, 0, 1000, 1000, 1) + move(20, 0, 520, 500, 0));
  await does('lesson: mark', `dispatchEvent(new Event('blur')); dispatchEvent(new Event('focus'))`);
  await js(move(20, 0, 520, 500, 0));
  check('a layout goes to a free letter', /T/.test(await text('task')), await text('task'));
  await does('lesson: layouts', move(500, 0, 500, 1000, 0) + move(20, 0, 520, 500, 0));
  await begin('together');
  const other = what => `dispatchEvent(new CustomEvent('practice', { detail: '${what}' }))`;
  await does('lesson: side by side', move(0, 0, 500, 1000, 0));
  await does('lesson: drag to another window', fire('Box', 'mousedown') + ';' + other('dropped'));
  if (await js('!!has.other_desktop')) await does('lesson: send to a desktop', other('away'));
  await does('lesson: close from the list', other('closed'));
  await does('lesson: on top', move(0, 0, 500, 1000, 0, 1) + move(0, 0, 500, 1000, 0, 0));
  await does('lesson: layouts of Windows', move(500, 0, 500, 500, 0, 0));
  await begin('notices');
  await does('lesson: login code', pasteIt('482913'));
  await does('lesson: last notifications', `dispatchEvent(new Event('blur')); dispatchEvent(new Event('focus'))`);
  await does('lesson: hidden icons', `dispatchEvent(new Event('blur')); dispatchEvent(new Event('focus'))`);
  await begin('layer');
  await does('lesson: arrows of the layer', `document.querySelector('#scene textarea').setSelectionRange(3, 3)`);
  await does('lesson: select with the layer', `document.querySelector('#scene textarea').setSelectionRange(0, 3)`);
  check('the page fits a narrow window', await js(`document.documentElement.scrollWidth <= innerWidth`));
  check('no errors in the page', errors.length === 0, errors.join('\n'));
  ws.close();
} catch (e) { check('no crash', false, e.stack); }
finally {
  win.kill();
  await sleep(500);
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
process.exit(failed);
