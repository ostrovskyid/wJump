# wJump plan

**Goal:** click anything on a Windows screen from the keyboard. Small, instant, and nothing extra.

A feature gets in only if it helps to find or click something. Speed comes before features.

## Where we are

Working prototype: `Ctrl+;` shows hints on the active window and its open menus; click,
double-click, right-click. 10 unit tests and 11 end-to-end checks pass.

Measured on 2026-12-23 (`--scan`, release build, warm runs):

| Window | Elements | Scan |
|---|---|---|
| Claude app | 114 | ~75 ms |
| Chrome | 277 | ~250 ms |
| File Explorer | 112 | ~190 ms |
| VS Code | 153 | ~90 ms |

The exe is 250 KB. It uses about 18 MB of memory while running.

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
- [ ] Elevated apps: Windows blocks clicks into them unless wJump is elevated too; check what
      the user sees, then decide

**Done when** hints work in every app used daily, or the exception is written down.

## 2. Fast

- [x] Measure the parts: nearly all time is the app walking its own element tree. Reading the
      results takes under 1 ms and drawing 2-7 ms
- [x] Compare 9 query variants: the existing bulk query was already the best
- [x] Long browser pages: skip branches that are scrolled out of view. Only used when a full scan
      of that window took over 120 ms and skipping proved faster (`src/strategy.rs`)
- [ ] First hint in an app after wJump starts is slower than the next ones (VS Code: 250 ms, then
      90 ms). Try warming up when a window gets focus, if it costs nothing noticeable
- [ ] File Explorer, ~190 ms: most of it is the folder sidebar, about 1 ms per folder. Skipping
      does not work there, it loses visible folders whose parent is scrolled away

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

## Later (wanted, after stage 5)

- [ ] Scroll mode: `j`/`k` and half pages, in the scroll area picked with a hint
- [ ] Drag: pick the start with one hint and the end with another
- [ ] Closed menus: find and run menu items without opening the menu first
- [ ] OCR: hints for visible text in apps that expose no elements; must not slow normal hints

## Not planned

Only if a real need shows up: grid mode, Vim mode, scripting, per-app settings.

**Windows only for now** (decided 2026-12-23). No cross-platform layer until a second system is wanted.

