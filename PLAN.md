# wJump plan

**Goal:** click anything on a Windows screen from the keyboard. Small, instant, and nothing extra.

A feature gets in only if it helps to find or click something. Speed comes before features.

## Where we are

All stages are written. 46 unit tests, 15 checks of the settings window and the 23 checks of
`tests/e2e.ps1` with real keys and clicks pass.

Items still marked "(written)" have not been tried on a real desktop yet.

Measured on 2026-12-23 (`--scan`, release build, warm runs):

| Window | Elements | Scan |
|---|---|---|
| Claude app | 114 | ~75 ms |
| Chrome | 277 | ~250 ms |
| File Explorer | 112 | ~190 ms |
| VS Code | 153 | ~90 ms |

The exe is about 560 KB. It uses about 18 MB of memory while running.

Known gaps:
- File Explorer, and the first scan of a long page, are too slow to feel instant.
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
- [ ] Elevated apps: Windows blocks clicks into them unless wJump is elevated too, and hides
      their keys from us. A message says so instead of showing hints (written; needs a try)

**Done when** hints work in every app used daily, or the exception is written down.

## 2. Fast

- [x] Measure the parts: nearly all time is the app walking its own element tree. Reading the
      results takes under 1 ms and drawing 2-7 ms
- [x] Compare 9 query variants: the existing bulk query was already the best
- [x] Long browser pages: skip branches that are scrolled out of view. Only used when a full scan
      of that window took over 120 ms and skipping proved faster (`src/strategy.rs`)
- Decided against: warming up an app when it gets focus. The first hint there is slower (VS Code:
  250 ms, then 90 ms), but warming up would keep accessibility running in every Chromium app
- Accepted: File Explorer, ~190 ms. Most of it is the folder sidebar, about 1 ms per folder.
  Skipping does not work there, it loses visible folders whose parent is scrolled away

Median scan time in ms, 1400x900 Chrome window, warm runs, same element count before and after:

| Page | Before | After |
|---|---|---|
| Test page with 700 rows | 398 | 163 |
| MDN CSS reference | 232 | 111 |
| Wikipedia, long article | 185 | 145 |
| Hacker News | 146 | 127 |
| GitHub repository | 105 | 114 (noise, same method) |
| Claude app | 65 | 64 |

The first scan of a slow page still takes the "before" time.

**Target:** hints visible within 100 ms in normal apps and 150 ms in a heavy Chrome page.

## 3. Search

- [x] `/` while hints are showing, type part of a name, matches are outlined and listed
- [x] `Enter` clicks the selected match; Ctrl / Shift choose double or right click
- [x] Best match first: whole name, then start of a word, then anywhere
- [ ] (written) Typed text follows the active keyboard layout, so Cyrillic names can be found
- [x] Entries of closed classic menus are found and run. Modern apps create menu entries
      only when the menu opens, so theirs can't be found

**Done when** a visible named item can be clicked by typing 2-4 letters of its name.

## 4. Whole screen

- [x] Include the taskbar. The active window waits at most 60 ms for it
- [ ] (written) Optionally include other visible windows, skipping covered elements

**Done when** switching apps through the taskbar works, and hints for the active window are
not slower than before.

## 5. Everyday comfort

- [ ] (written) Tray icon with Settings and Quit
- [ ] (written) Start with Windows (off by default)
- [x] Settings file with checked values; changes apply without a restart
- [x] Settings window with import and export

## 6. More ways to act

- [x] Scroll mode with its own hotkey: `j`/`k`, half pages, top and end
- [x] Drag: `Tab` to drag, then the start hint and the end hint
- [x] Hints again by themselves when a hint opens a menu, or after a right-click. Only the
      new items get them
- [x] OCR: automatic when a window has nothing to click, or on demand with `Space`

## Not planned

Only if a real need shows up: grid mode, Vim mode, scripting, per-app settings.

**Windows only for now** (decided 2026-12-23). No cross-platform layer until a second system is wanted.

