# wJump plan

**Goal:** click anything on a Windows screen from the keyboard. Small, instant, and nothing extra.

A feature gets in only if it helps to find or click something. Speed comes before features.

## Where we are

Working prototype: `Ctrl+;` shows hints on the active window and its open menus; click,
double-click, right-click. 7 unit tests and 9 end-to-end checks pass.

Measured on 2026-12-23 (`--scan`, release build, warm runs):

| Window | Elements | Scan |
|---|---|---|
| Claude app | 114 | ~75 ms |
| Chrome | 277 | ~250 ms |

The exe is 250 KB. It uses about 18 MB of memory while running.

Known gaps:
- Chrome is too slow to feel instant.
- Several windows returned 0 elements in the first scan. Minimized or hidden windows would
  explain it, but that was not checked.
- Not tested: File Explorer, VS Code, several monitors, mixed display scaling, elevated apps.
- If a scan finds nothing or fails, the user sees nothing at all.

## 1. Reliable

- [ ] Check File Explorer, VS Code, Chrome, Windows Settings and Office/PDF apps in real use;
      list what is missing or wrongly labelled
- [ ] Explain the windows that returned 0 elements
- [ ] Retry once when the UI changes mid-scan ("element not available", 0x80040201)
- [ ] Show a short message when there is nothing to hint
- [ ] Test two monitors with different scaling
- [ ] Decide on elevated apps: document the limit, or offer "run as administrator"

**Done when** hints work in every app used daily, or the exception is written down.

## 2. Fast

- [ ] Log the scan in parts: UI Automation query, reading results, drawing
- [ ] Find out why Chrome needs ~250 ms and try: fewer conditions, control view only,
      searching the page separately from the browser frame
- [ ] If the query itself is the limit, try scanning in the background when a window gets
      focus and reusing the result only while it is still valid
- [ ] Keep a before/after table of `--scan` numbers here

**Target:** hints visible within 100 ms in normal apps and 150 ms in a heavy Chrome page.

## 3. Search

- [ ] Press `/` while hints are showing, type part of a name, matches stay highlighted
- [ ] `Enter` clicks the best match; the same modifiers choose double or right click
- [ ] Best match first: whole name, then start of a word, then anywhere
- [ ] Typed text must follow the active keyboard layout, so Cyrillic names can be found
      (hint labels use physical keys and stay as they are)

**Done when** a visible named item can be clicked by typing 2-4 letters of its name.

## 4. Whole screen

- [ ] Include the taskbar
- [ ] Optionally include other visible windows, skipping covered elements

**Done when** switching apps through the taskbar works, and hints for the active window are
not slower than before.

## 5. Everyday comfort

- [ ] Tray icon with Quit
- [ ] Start with Windows (off by default)
- [ ] Small settings file: hotkey, hint letters, font size

## Not planned

Only if a real need shows up: grid mode, scroll mode, drag, OCR, closed menus, Vim mode,
scripting, per-app settings.

**Windows only for now** (decided 2026-12-23). No cross-platform layer until a second system is wanted.

