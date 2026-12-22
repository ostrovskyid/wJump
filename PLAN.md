# wJump plan

**Goal:** click anything on a Windows screen from the keyboard. Small, instant, and nothing extra.

A feature gets in only if it helps to find or click something. Speed comes before features.

## Where we are

Working prototype: `Ctrl+;` shows hints on the active window and its open menus; click,
double-click, right-click. 7 unit tests and 11 end-to-end checks pass.

Measured on 2026-12-23 (`--scan`, release build, warm runs):

| Window | Elements | Scan |
|---|---|---|
| Claude app | 114 | ~75 ms |
| Chrome | 277 | ~250 ms |
| File Explorer | 112 | ~190 ms |
| VS Code | 153 | ~90 ms |

The exe is 250 KB. It uses about 18 MB of memory while running.

Known gaps:
- Chrome and File Explorer are too slow to feel instant.
- Not tested: several monitors, mixed display scaling, elevated apps.

## 1. Reliable

- [x] Explain the windows that returned 0 elements: all were hidden or invisible helper windows
- [x] File Explorer: 112 -> 68 hints by skipping the per-column cells of each file
- [x] VS Code, Windows Settings, Chrome and Claude app return sensible elements
- [x] Retry once when the UI changes mid-scan (no automated test, hard to trigger on purpose)
- [x] Show a short message when there is nothing to hint, or the window can't be read
- [ ] Use it daily for a few days and list what is missing or wrongly labelled
- [ ] Telegram, Warp, Superhuman, Raycast: check with their windows open
- [ ] Two monitors with different scaling (only one monitor was available)
- [ ] Elevated apps: Windows blocks clicks into them unless wJump is elevated too; check what
      the user sees, then decide

**Done when** hints work in every app used daily, or the exception is written down.

## 2. Fast

- [ ] Log the scan in parts: UI Automation query, reading results, drawing
- [ ] Find out why File Explorer needs ~190 ms (skipping cells did not measurably change it)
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

