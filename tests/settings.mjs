// Drives the real settings window through WebView2's debugging port. Needs no keyboard or mouse,
// and uses its own settings file, so it also works while the screen is locked.
// Usage: node tests/settings.mjs [wjump.exe]
import { spawn } from 'node:child_process';
import { mkdtempSync, readFileSync, writeFileSync, rmSync, existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const exe = process.argv[2] ?? 'target/release/wjump.exe';
const dir = mkdtempSync(join(tmpdir(), 'wjump-settings-'));
const config = join(dir, 'config.ini'), log = join(dir, 'app.log'), port = 9300 + process.pid % 500;
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function until(check, ms = 8000) {
  for (const end = Date.now() + ms; Date.now() < end; await sleep(30)) { const v = await check(); if (v) return v; }
  return false;
}
// Fills in the open file dialog of a process and presses its main button.
const answerDialog = (pid, file) => new Promise(done => {
  const script = `
Add-Type -Namespace D -Name U -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr SendMessage(IntPtr h, uint m, IntPtr w, string l);
public static IntPtr Edit(IntPtr parent) {
  for (IntPtr c = FindWindowEx(parent, IntPtr.Zero, null, null); c != IntPtr.Zero; c = FindWindowEx(parent, c, null, null)) {
    if (!IsWindowVisible(c)) continue;
    if (FindWindowEx(parent, IntPtr.Zero, "Edit", null) == c) return c;
    IntPtr e = Edit(c); if (e != IntPtr.Zero) return e;
  }
  return IntPtr.Zero;
}
public static IntPtr Dialog(uint pid) {
  for (IntPtr h = FindWindowEx(IntPtr.Zero, IntPtr.Zero, "#32770", null); h != IntPtr.Zero; h = FindWindowEx(IntPtr.Zero, h, "#32770", null)) {
    uint p; GetWindowThreadProcessId(h, out p); if (p == pid && IsWindowVisible(h)) return h;
  }
  return IntPtr.Zero;
}
'@
foreach ($i in 1..100) { $d = [D.U]::Dialog(${pid}); if ($d -ne 0) { $e = [D.U]::Edit($d); if ($e -ne 0) { break } }; Start-Sleep -Milliseconds 50 }
if (-not $e) { 'no dialog'; exit }
Start-Sleep -Milliseconds 400
[void][D.U]::SendMessage($e, 0xC, 0, '${file}'); [void][D.U]::PostMessage($d, 0x111, 1, 0); 'answered'`;
  const p = spawn('pwsh', ['-NoProfile', '-Command', script]); let out = '';
  p.stdout.on('data', d => out += d); p.stderr.on('data', d => out += d); p.on('close', () => done(out.trim()));
});
// Whether the page is really drawn in the window. Its contents answer to the test even when it is not.
const pageVisible = pid => new Promise(done => {
  const script = `
Add-Type -Namespace V -Name U -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
public static bool Page(uint pid) {
  for (IntPtr h = IntPtr.Zero; (h = FindWindowEx(IntPtr.Zero, h, "wJumpSettings", null)) != IntPtr.Zero;) {
    uint p; GetWindowThreadProcessId(h, out p);
    if (p == pid) return IsWindowVisible(FindWindowEx(h, IntPtr.Zero, "Chrome_WidgetWin_0", null));
  }
  return false;
}
'@
[V.U]::Page(${pid})`;
  const p = spawn('pwsh', ['-NoProfile', '-Command', script]); let out = '';
  p.stdout.on('data', d => out += d); p.stderr.on('data', d => out += d); p.on('close', () => done(out.trim() === 'True'));
});
// Whether a process shows a message box.
const hasDialog = pid => new Promise(done => {
  const script = `
Add-Type -Namespace M -Name U -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
[DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
public static bool Box(uint pid) {
  for (IntPtr h = IntPtr.Zero; (h = FindWindowEx(IntPtr.Zero, h, "#32770", null)) != IntPtr.Zero;) { uint p; GetWindowThreadProcessId(h, out p); if (p == pid) return true; }
  return false;
}
'@
foreach ($i in 1..150) { if ([M.U]::Box(${pid})) { 'box'; exit }; Start-Sleep -Milliseconds 50 }`;
  const p = spawn('pwsh', ['-NoProfile', '-Command', script]); let out = '';
  p.stdout.on('data', d => out += d); p.on('close', () => done(out.trim() === 'box'));
});
let failed = 0;
const check = (what, ok, detail = '') => { console.log(`${ok ? 'PASS' : 'FAIL'}  ${what}${ok ? '' : '  ' + detail}`); if (!ok) failed++; };

writeFileSync(config, 'font_size = 17\nletters = ASDFGHJKL\n');
const app = spawn(exe, ['--config', config, '--log', log]);
const env = { ...process.env, WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`, LOCALAPPDATA: dir };
let win;
try {
  check('the app starts', await until(() => existsSync(log) && readFileSync(log, 'utf8').includes('ready')));
  const loads = () => readFileSync(log, 'utf8').split('settings loaded').length - 1;
  const opened = Date.now();
  win = spawn(exe, ['--settings', '--config', config], { env });
  const page = await until(async () => {
    try { return (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(t => t.type === 'page'); } catch { return null; }
  }, 20000);
  if (!page) throw new Error('settings window did not open');
  const ws = new WebSocket(page.webSocketDebuggerUrl);
  await new Promise(r => ws.onopen = r);
  let id = 0; const waiting = new Map();
  ws.onmessage = m => { const d = JSON.parse(m.data); waiting.get(d.id)?.(d.result ?? d); };
  const cdp = (method, params = {}) => new Promise((r, no) => { waiting.set(++id, r); setTimeout(() => no(new Error(method + ' got no answer')), 5000).unref(); ws.send(JSON.stringify({ id, method, params })); });
  const js = async expression => (await cdp('Runtime.evaluate', { expression, returnByValue: true })).result?.value;
  const status = () => js(`document.getElementById('status').textContent`);
  await cdp('Emulation.setFocusEmulationEnabled', { enabled: true }); // key events need a focused page
  const press = async (code, key, vk, modifiers) => {
    await cdp('Input.dispatchKeyEvent', { type: 'rawKeyDown', code, key, windowsVirtualKeyCode: vk, modifiers });
    await cdp('Input.dispatchKeyEvent', { type: 'keyUp', code, key, windowsVirtualKeyCode: vk, modifiers });
  };
  const set = (what, value) => js(`(()=>{const e=document.getElementById('${what}');e[e.type==='checkbox'?'checked':'value']=${JSON.stringify(value)};e.dispatchEvent(new Event('input',{bubbles:true}))})()`);

  check('the form shows the saved settings', await until(() => js(`document.getElementById('font_size').value==='17' && document.getElementById('letters').value==='ASDFGHJKL'`)));
  console.log(`      opened in ${Date.now() - opened} ms`);
  check('the page is visible in the window', await pageVisible(win.pid));
  check('Save is off until something changes', await js(`document.getElementById('save').disabled`));

  await js(`document.querySelector('[data-key=hotkey]').focus(); document.querySelector('[data-key=hotkey]').click()`);
  await press('KeyJ', 'j', 74, 0);
  check('a hotkey without Ctrl, Alt or Win is refused', (await status()).startsWith('Add Ctrl'));
  await press('KeyJ', 'J', 74, 1 | 2);
  check('a hotkey can be recorded', await js(`keys.hotkey`) === 'ctrl+alt+j', await js('keys.hotkey'));
  const pickTheme = name => js(`[...document.querySelectorAll('#themes button')].find(b => b.textContent === '${name}').click()`);
  await pickTheme('Nord');
  check('a theme sets borders and shadows too, and is marked', await js(`document.getElementById('hint_shadow').checked && document.getElementById('hint_border').value === '0' && all('#themes [aria-pressed=true]').map(b => b.textContent).join() === 'Nord'`));
  await pickTheme('Dark');
  check('text can be read in all themes', await js(`(() => {
    const light = c => [1, 3, 5].map(i => parseInt(c.substr(i, 2), 16) / 255).map(x => x < 0.04 ? x / 12.92 : ((x + 0.055) / 1.055) ** 2.4).reduce((sum, x, i) => sum + x * [0.2126, 0.7152, 0.0722][i], 0);
    const contrast = (a, b) => { const [x, y] = [light(a), light(b)].sort((m, n) => n - m); return (x + 0.05) / (y + 0.05); };
    return Object.entries(themes).filter(([, t]) => t.slice(0, 4).some(c => contrast(c, t[4]) < 4.5) || contrast(t[8], t[7]) < 4.5 || contrast(t[8], t[9]) < 4.5 || contrast(t[6], t[7]) < 4.5 || contrast(t[6], t[9]) < 3).map(t => t[0]).join();
  })()`) === '');
  await set('hint_padding', 6); await set('outline_width', 3); await set('hint_lowercase', true);
  const shownPage = () => js(`current.dataset.title`);
  check('the preview shows small letters', await js(`document.querySelector('#hint-preview b').textContent`) === 'a');
  await set('hint_place', 'center'); await set('bar_place', 'top'); await set('hint_font', 'Verdana'); await set('bar_opacity', 80);
  check('the preview follows the form', await js(`(() => { const b = document.querySelector('#hint-preview b'), bar = document.getElementById('bar-preview'); return b.style.fontFamily.includes('Verdana') && b.style.top === '50%' && bar.style.background.includes('80%') && bar.firstElementChild.className === 'query' })()`));
  await set('hint_place', 'beside');
  check('the preview shows a hint beside its item', await js(`(() => { const b = document.querySelector('#hint-preview b'); return b.getBoundingClientRect().right <= b.parentNode.getBoundingClientRect().left })()`));
  await set('hint_place', 'above');
  check('and above it', await js(`(() => { const b = document.querySelector('#hint-preview b'); return b.getBoundingClientRect().bottom <= b.parentNode.getBoundingClientRect().top + 1 })()`));
  await set('hint_place', 'center'); await set('select_by', 'letters');
  check('a way to select text says how it works', (await js(`document.getElementById('select-how').textContent`)).startsWith('No hints until you type'));
  await set('dock_left', 'windows, clock');
  await js(`document.getElementById('save').click()`);
  check('a part of the dock can be there only once', await until(async () => (await status()).startsWith('Right: clock')) && await shownPage() === 'Dock', await status());
  await js(`document.getElementById('pin').onfocus()`); // it has no real focus while the screen is locked
  check('installed apps can be chosen for the dock', await until(() => js(`all('#installed option').length > 5`), 8000));
  await js(`(() => { const p = document.getElementById('pin'); p.value = all('#installed option')[0].value.toLowerCase(); p.dispatchEvent(new Event('input', { bubbles: true })); const b = document.getElementById('button'); b.onfocus(); b.value = 'mute'; b.dispatchEvent(new Event('change', { bubbles: true })); b.value = 'mute'; b.dispatchEvent(new Event('change', { bubbles: true })); })()`);
  check('they and buttons go to the list, once', await js(`document.getElementById('dock_apps').value + '|' + document.getElementById('dock_buttons').value`) === await js(`all('#installed option')[0].value`) + '|mute', await js(`document.getElementById('dock_buttons').value`));
  await js(`icon.onfocus()`);
  check('icons next to the clock can be chosen', await until(() => js(`icon.children.length > 1`), 3000));
  await js(`icon.value = icon.children[1].value; icon.onchange()`);
  check('and go to their list', await js(`$('dock_tray').value !== '' && icon.value === ''`));
  await set('dock_tray', 'Mail, Cloud');
  await set('dock_right', 'language');
  const onDock = () => js(`sides.map(s => $(s.dataset.side).value).join(' | ')`), drawn = () => js(`sides.map(s => all('button', s).map(b => b.dataset.part).join(', ')).join(' | ')`);
  check('the drawn dock shows what is where', await drawn() === 'windows, clock | desktops | language' && await js(`all('#dock-rest button').length + onStrip().length === Object.keys(parts).length`), await drawn());
  await js(`document.querySelector('#dock-rest [data-part=volume]').click()`);
  check('a click puts a part on it', await onDock() === 'windows, clock | desktops | volume, language', await onDock());
  await press('ArrowLeft', 'ArrowLeft', 37, 8);
  const moved = await onDock();
  await press('ArrowLeft', 'ArrowLeft', 37, 8); await press('KeyH', 'h', 72, 0);
  check('keys move it, also to another side, and walk along the dock', moved === 'windows, clock | desktops, volume | language' && await onDock() === 'windows, clock | volume, desktops | language' && await js(`document.activeElement.dataset.part`) === 'clock', `${moved}; ${await onDock()}`);
  await press('KeyL', 'l', 76, 0); await press('Delete', 'Delete', 46, 0);
  check('Delete takes one off', await onDock() === 'windows, clock | desktops | language' && await js(`document.activeElement.dataset.part`) === 'desktops', await onDock());
  const centerOf = async what => JSON.parse(await js(`(() => { const e = document.querySelector('${what}'); e.scrollIntoView({ block: 'nearest' }); const r = e.getBoundingClientRect(); return JSON.stringify([r.left + r.width / 2, r.top + r.height / 2, r.right]); })()`));
  const mouse = (type, x, y) => cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 });
  const drag = async (what, to, letGo = true) => {
    await js(`$('dock-editor').scrollIntoView({ block: 'center' })`);
    const [x, y] = await centerOf(what); await mouse('mousePressed', x, y);
    for (const part of [0.3, 0.7, 1]) await mouse('mouseMoved', x + (to[0] - x) * part, y + (to[1] - y) * part);
    if (letGo) await mouse('mouseReleased', ...to);
  };
  await js(`$('dock-editor').scrollIntoView({ block: 'center' })`);
  const end = await centerOf('#dock-strip [data-side=dock_right]'), rest = await centerOf('#dock-rest');
  await drag('#dock-strip [data-part=clock]', [end[2] - 2, end[1]]);
  check('a part can be dragged to another side', await onDock() === 'windows | desktops | language, clock', await onDock());
  await drag('#dock-rest [data-part=battery]', [(await centerOf('#dock-strip [data-part=clock]'))[0] - 12, end[1]]);
  check('one that is not on it can be dragged there', await onDock() === 'windows | desktops | language, battery, clock', await onDock());
  await drag('#dock-strip [data-part=battery]', [rest[0], rest[1] + 60], false);
  const gone = await drawn(); await press('Escape', 'Escape', 27, 0); await mouse('mouseReleased', rest[0], rest[1] + 60);
  check('Esc puts back what is being dragged', gone === 'windows | desktops | language, clock' && await drawn() === await onDock() && (await onDock()).includes('battery'), `${gone}; ${await drawn()}`);
  await drag('#dock-strip [data-part=battery]', [rest[0], rest[1] + 60]);
  check('dragged off the dock, it is gone', await onDock() === 'windows | desktops | language, clock', await onDock());
  await js(`undoDock.click()`);
  check('the way back to the default is for all sides', await onDock() === await js(`sides.map(s => defaults[s.dataset.side]).join(' | ')`) && await js(`undoDock.hidden`));
  await set('dock_left', 'windows, clock'); await set('dock_right', 'language');
  await set('desktop_keys', 'ctrl+alt'); await set('dock_names', 'none');
  await set('font_size', 20); await set('taskbar', false); await set('click_color', '#ff8800');
  await set('key_hints', 'z'); await set('off_in', 'Game.exe, mstsc'); await set('layer_keys', 'h=left\n  x=ctrl+w'); await set('apps', '[chrome.exe]\nfont_size = 16');
  const before = loads();
  await js(`document.getElementById('save').click()`);
  check('Save says so', await until(async () => await status() === 'Saved'), await status());
  const text = readFileSync(config, 'utf8');
  check('the file has the new settings', ['dock = off', 'desktop_keys = ctrl+alt', 'dock_buttons = mute', 'dock_names = none', 'dock_left = windows, clock', 'dock_right = language', 'hotkey = ctrl+alt+j', 'layer = false', 'layer_keys = h=left x=ctrl+w', 'font_size = 20', 'taskbar = false', 'click_color = #ff8800', 'letters = ASDFGHJKL', 'bar_color = #1a1d27', 'hint_corners = 4', 'hint_padding = 6', 'hint_lowercase = true', 'hint_shadow = false', 'outline_width = 3', 'bar_border_color = #3a4670', 'bar_spacing = 12', 'bar_key_caps = false', 'bar_icons = true', 'hint_place = center', 'select_by = letters', 'bar_place = top', 'hint_font = Verdana', 'bar_opacity = 80', 'leader = ctrl+space', "switch_hotkey = ctrl+'", 'key_hints = z', 'key_repeat = .', 'key_center = c', 'key_take_left = H', 'key_snap_left = H', 'off_in = game, mstsc', '[chrome]'].every(l => text.toLowerCase().includes(l.toLowerCase())), text);
  check('app rules stay apart from the general settings', await js(`document.getElementById('apps').value`) === '[chrome]\nfont_size = 16' && await js(`document.getElementById('font_size').value`) === '20', await js(`document.getElementById('apps').value`));
  check('the running app takes them over', await until(() => loads() > before));

  const open = n => js(`go(pages[${n}])`), shows = () => js(`current.dataset.title`);
  await open(0); await js(`document.querySelector('nav button').focus()`);
  await press('KeyS', 'і', 83, 0);
  check('a letter goes to its page in any keyboard layout', await shows() === 'Leader keys', await shows()); // letters are ASDF...
  await js(`document.getElementById('key_input').focus()`);
  await press('KeyZ', 'Я', 90, 8);
  check('a command key is pressed, not typed', await js(`document.getElementById('key_input').value`) === 'Z');
  await press('KeyZ', 'я', 90, 0);
  check('a key used twice is shown at once', await js(`document.querySelectorAll('.clash').length`) === 2);
  await js(`document.getElementById('save').click()`);
  check('and is not saved', await until(async () => (await status()).includes('same key')) && readFileSync(config, 'utf8') === text, await status());
  await js(`document.getElementById('key_input').closest('.row').querySelector('.undo').click()`);
  check('one setting goes back to its default', await js(`document.getElementById('key_input').value`) === 'i' && await js(`document.getElementById('key_hints').value`) === 'z');
  const setLinks = lines => js(`(() => { const e = document.getElementById('links'); e.value = ${JSON.stringify(lines)}; e.dispatchEvent(new Event('input', { bubbles: true })); document.getElementById('save').click(); })()`);
  await setLinks('g | Google | https://a.b/');
  check('a link without a gap is explained', await until(async () => (await status()).startsWith('Links with a gap: ') && (await status()).includes('%s')), await status());
  await setLinks('g | Google | https://a.b/?q=%s\n\nw | Wiki | https://w.org/%s');
  check('links are saved', await until(() => /^link = g \| Google \| https:\/\/a\.b\/\?q=%s\r?\nlink = w \| Wiki/m.test(readFileSync(config, 'utf8'))), readFileSync(config, 'utf8').match(/^link.*/m)?.[0]);
  await setLinks('');
  check('and removed again', await until(async () => !/^link =/m.test(readFileSync(config, 'utf8')) && await js(`document.getElementById('save').disabled`)));
  await js(`document.getElementById('add-snippet').click()`);
  await js(`(() => { const row = document.querySelector('.snippet'); row.querySelector('.name').value = 'Address'; row.querySelector('.steps').value = 'C:\\\\new\\nCity | 5'; refresh(); document.getElementById('clipboard_history').click(); document.getElementById('save').click(); })()`);
  check('a snippet of two lines and the clipboard history are saved', await until(() => { const t = readFileSync(config, 'utf8'); return t.includes('snippet = Address | C:\\\\new\\nCity | 5') && t.includes('clipboard_history = true'); }), readFileSync(config, 'utf8').match(/^snippet.*/m)?.[0]);
  check('and shown as they were', await until(() => js(`document.getElementById('save').disabled && document.querySelector('.snippet .steps').value === 'C:\\\\new\\nCity | 5'`)));
  await js(`document.querySelector('.snippet button').click(); document.getElementById('clipboard_history').click(); document.getElementById('save').click()`);
  check('and removed', await until(async () => !/^snippet/m.test(readFileSync(config, 'utf8')) && await js(`document.getElementById('save').disabled`)));
  await js(`go(pages.find(p => p.dataset.title === 'Leader keys'))`); // the wrong link led to its page
  await js(`document.getElementById('add').click()`);
  await press('KeyZ', 'я', 90, 0);
  check('a sequence with the key of a command is shown at once', await js(`document.querySelectorAll('.clash').length`) === 2);
  await press('KeyN', 'Т', 78, 8);
  await js(`(() => { const row = document.querySelector('.sequence'); row.querySelector('.name').value = 'New | note'; row.querySelector('.steps').value = 'ctrl+n type "a | b" hop'; refresh(); document.getElementById('save').click(); })()`);
  check('a wrong step is explained', await until(async () => (await status()).startsWith('Your own keys: ') && (await status()).includes('hop')) && await shows() === 'Leader keys', await status());
  await js(`document.querySelector('.steps').value = 'ctrl+n type "a | b"'; refresh(); document.getElementById('save').click()`);
  check('a sequence is saved', await until(() => readFileSync(config, 'utf8').includes('sequence = N | New   note | ctrl+n type "a | b"')) && await js(`document.querySelectorAll('.sequence').length === 1 && document.getElementById('save').disabled`), readFileSync(config, 'utf8').match(/^sequence.*/m)?.[0]);
  await js(`document.querySelector('.sequence button').click(); document.getElementById('save').click()`);
  check('and removed again', await until(() => readFileSync(config, 'utf8') === text));
  // Recorded while the window is open: it takes the steps when wJump opens it once more.
  const recorded = join(dir, 'config.recorded');
  writeFileSync(recorded, 'a password\nctrl+n type "a | b" enter');
  spawn(exe, ['--settings', '--config', config], { env });
  const row = () => js(`[...document.querySelectorAll('.sequence input')].map(i => i.value).join('~')`);
  check('recorded steps are added', await until(async () => await row() === '~~ctrl+n type "a | b" enter') && !existsSync(recorded), await row());
  check('it says what was left out, and waits for the key', (await status()).endsWith('Left out: a password') && await js(`document.activeElement === document.querySelector('.sequence .cap input')`), await status());
  check('nothing is saved yet', readFileSync(config, 'utf8') === text && !await js(`document.getElementById('save').disabled`));
  await js(`document.getElementById('discard').click()`);
  await js(`document.querySelector('[data-board=q]').click(); document.getElementById('record').click()`);
  await press('KeyT', 'е', 84, 2);
  check('a CapsLock key is set on the drawn keyboard', await js(`document.getElementById('layer_keys').value`) === 'h=left x=ctrl+w q=ctrl+t', await js(`document.getElementById('layer_keys').value`));
  await js(`document.getElementById('discard').click()`);
  check('Discard brings the saved settings back', await js(`document.getElementById('layer_keys').value`) === 'h=left x=ctrl+w' && await js(`document.getElementById('save').disabled`));
  await js(`document.getElementById('find').value = 'taskbar'; document.getElementById('find').dispatchEvent(new Event('input', { bubbles: true }))`);
  const listed = await js(`all('main .row').filter(r => r.offsetParent).map(r => r.querySelector('label').htmlFor).sort().join()`);
  check('settings can be searched', listed === 'dock_buttons,dock_place,dock_tray,hide_taskbar,key_taskbar,taskbar', listed);
  const search = async words => { await set('find', words); return js(`all('main .row').filter(r => r.offsetParent).map(r => r.textContent.trim()).join('; ')`); };
  check('by other words', (await search('startup')).startsWith('Start with Windows') && (await search('transparent')).startsWith('Opacity'), await search('startup'));
  check('with typing mistakes', (await search('opasity')).startsWith('Opacity') && (await search('tasbkar')).includes('; Taskbar'), await search('opasity'));
  check('by the keys that are set', (await search('ctrl+alt+j')).startsWith('Show hints') && (await js(`document.getElementById('found').textContent`)).startsWith('1 found'), await search('ctrl+alt+j'));
  check('typed in another keyboard layout', (await search('ефылифк')).includes('; Taskbar') && (await search('іскщдд ыз')).startsWith('Scroll speed'), await search('ефылифк'));
  check('nonsense finds nothing', await search('xyzzyx') === '' && await js(`!document.getElementById('nothing').hidden`), await search('xyzzyx'));
  await js(`document.getElementById('find').focus()`); await press('Escape', 'Escape', 27, 0);
  check('Esc leaves the search', await js(`document.getElementById('find').value === '' && !document.body.classList.contains('finding')`));
  await open(0);

  const ext = () => js(`(r => r ? [r.dataset.id, r.dataset.state, r.querySelectorAll('button').length].join() : '')(document.querySelector('#extensions .row[data-id]'))`);
  await until(async () => await js(`document.querySelectorAll('#example option').length`) === 5);
  await js(`(e => { e.value = 'awake'; e.dispatchEvent(new Event('change')); })(document.getElementById('example'))`);
  check('an example of an extension is added, but not allowed', await until(async () => await ext() === 'awake,new,1') && existsSync(join(dir, 'extensions', 'awake', 'awake.ps1')) && !existsSync(join(dir, 'config.allowed')), await ext());
  await js(`document.querySelector('#extensions button').click()`);
  check('it can be allowed', await until(async () => await ext() === 'awake,on,2'), await ext());
  writeFileSync(join(dir, 'extensions', 'awake', 'awake.ps1'), '# mine');
  await js(`document.getElementById('ext-again').click()`);
  check('a changed file takes that back', await until(async () => await ext() === 'awake,changed,1'), await ext());
  check('and the settings to save stay as they are', readFileSync(config, 'utf8') === text);

  await set('letters', 'AA');
  await js(`document.getElementById('save').click()`);
  check('a wrong value is explained and not saved', await until(async () => (await js(`document.getElementById('status').className`)) === 'bad') && readFileSync(config, 'utf8') === text, await status());
  await js(`document.getElementById('discard').click()`);
  await set('apps', '# mine\nfont_size = 24');
  await js(`document.getElementById('save').click()`);
  check('app rules without the app are not saved for all apps', (await status()).includes('brackets') && await shows() === 'Apps' && readFileSync(config, 'utf8') === text, await status());
  await js(`document.getElementById('discard').click()`);
  await set('letters', 'AA');
  await js(`document.getElementById('save').click()`);
  check('and the page goes there', await until(async () => await shows() === 'Behavior') && (await status()).startsWith('Letters: '), await status());
  await js(`document.getElementById('reset').click()`);
  check('Reset fills in the defaults but does not save', await until(async () => await js(`document.getElementById('font_size').value`) === '13') && readFileSync(config, 'utf8') === text);

  const exported = join(dir, 'shared.ini');
  await set('font_size', 25);
  await js(`document.getElementById('export').click()`);
  const answer = await answerDialog(win.pid, exported);
  check('Export writes a file', await until(async () => existsSync(exported) && (await status()).startsWith('Exported')) && readFileSync(exported, 'utf8').includes('font_size = 25'), `${answer}; ${await status()}`);
  await set('font_size', 9);
  await js(`document.getElementById('import').click()`);
  const second = await answerDialog(win.pid, exported);
  check('Import fills in the form', await until(async () => await js(`document.getElementById('font_size').value`) === '25'), `${second}; ${await status()}`);
  check('Import changes nothing until saved', readFileSync(config, 'utf8') === text);

  const on = () => readFileSync(log, 'utf8').split('hotkeys on').length - 1;
  const hotkeys = on();
  await js(`document.querySelector('[data-key=hotkey]').click()`);
  await sleep(200);
  win.kill();
  check('hotkeys come back if the window dies while recording one', await until(() => on() > hotkeys, 3000));
  ws.close();
  // A folder can't be read as a file. Defaults in the form would replace the settings with the next save.
  win = spawn(exe, ['--settings', '--config', dir], { env });
  check('settings that can\'t be read are not shown as defaults', await hasDialog(win.pid));
} catch (e) { check('no crash', false, e.stack); }
finally {
  win?.kill(); app.kill();
  await sleep(500);
  rmSync(dir, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
}
process.exit(failed);
