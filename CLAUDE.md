# wJump

Windows tool: press `Ctrl+;`, type the hint shown on an item, and it gets clicked.
The user chose to build this instead of using neru because they want **only the needed
functions, lightweight and very fast**. Do not add features outside [PLAN.md](PLAN.md)
without asking. **Windows only for now**: no cross-platform abstractions. Work through its stages in order and tick items off when they are verified.

## Commands

```powershell
cargo test                        # unit tests (pure logic)
cargo clippy --all-targets        # keep it free of warnings
cargo build --release             # target\release\wjump.exe
node tests/settings.mjs           # real settings window, own config; no keyboard or mouse needed
pwsh tests/e2e.ps1                # real hotkey, keys and clicks in a test window
target\release\wjump.exe --settings       # settings window (--config FILE for another file)
target\release\wjump.exe --log FILE       # run with a log (timings, actions)
target\release\wjump.exe --scan HWND 5    # time 5 scans of a window
target\release\wjump.exe --dump HWND      # list hint, name, type, position
target\release\wjump.exe --menus HWND     # entries of closed classic menus
target\release\wjump.exe --ocr HWND       # text read from a window, with timing
target\release\wjump.exe --quit
```

- If `cargo` is not found, the shell predates the install: add `%USERPROFILE%\.cargo\bin` to PATH.
- Run `--quit` before a release build and before the e2e test: a running exe is locked, and
  only one instance is allowed.
- The e2e test takes over keyboard and mouse for about half a minute. Tell the user before running
  it. It can't run while the screen is locked (there is no foreground window then).
- Tests must pass `--config`, so they never touch the user's settings or the autostart entry.
- The release exe is a windowed program. PowerShell only waits for it and captures its output
  when it is piped: `wjump.exe --dump $h | ForEach-Object { $_ }`.

## Structure

hotkey -> `worker` (threads: `scanner`, `menus`, `ocr`) -> `Vec<Element>` -> mode -> `Action`

The settings window is a separate process of the same exe, so the resident one stays small. They
talk through the config file plus `MSG_RELOAD` and `MSG_PAUSE`.

| File | Role |
|---|---|
| `src/model.rs` | `Element`, `Rect`, `Action`, dedup. No Windows code |
| `src/hints.rs` | labels, key handling, badge placement. No Windows code |
| `src/scanner.rs` | finds elements through UI Automation |
| `src/strategy.rs` | picks full scan or skip-hidden scan per browser window. No Windows code |
| `src/opened.rs` | which items appeared after a click that opened a menu. No Windows code |
| `src/keyboard.rs` | keyboard hook, installed only while hints are showing |
| `src/overlay.rs` | the window that draws the badges |
| `src/input.rs` | what a key press is. No Windows code |
| `src/search.rs`, `src/scroll.rs` | the search and scroll modes. No Windows code |
| `src/config.rs` | settings: parsing, checking, writing. No Windows code |
| `src/files.rs` | where settings are stored, start with Windows |
| `src/settings.rs`, `src/settings.html` | settings window (WebView2) |
| `src/worker.rs` | background threads; merges the active window, taskbar and other windows |
| `src/desktop.rs` | which windows exist, what covers what, elevated apps |
| `src/menus.rs`, `src/ocr.rs` | closed classic menus, text on the screen |
| `src/tray.rs` | tray icon and its menu |
| `src/action.rs` | mouse input: click, drag, wheel |
| `src/session.rs` | what keys and scan results lead to, for a whole session. No Windows code |
| `src/app.rs` | message loop; carries out what `session.rs` decides |
| `build.rs`, `assets/` | icon and version details in the exe |

A new mode belongs next to `hints.rs`: pure logic with unit tests. A new setting goes into
`config.rs`, and into both the form and the `order` list in `settings.html`.

## Rules that are easy to break

- **Speed:** element properties are read in one cached bulk query (`FindAllBuildCache`). Never
  read a live property per element; each one is a cross-process call. A property that is needed
  must be added to the cache request. Compare `--scan` before and after touching the scanner.
- **Skip-hidden scan:** browser windows only. In tree lists (File Explorer) a visible item can sit
  below a hidden parent and would be lost. After changing it, compare element counts, not just time.
- **Focus:** the overlay must never take focus, or open menus close. That is why keys come from
  a hook instead of a focused window.
- **Hook:** keep the callback tiny, it delays every keystroke on the system. It must also stay
  installed until swallowed keys are released, otherwise they leak into the app.
- **UI thread:** scans never run on it; an app can hang for seconds. Stale results are dropped
  by session id.
- **Keyboard layouts:** hint letters are matched by virtual key code so they work with Cyrillic
  and other layouts.
- **Clicks:** held Shift/Ctrl is released before clicking, otherwise the app sees Shift+click.
- **Administrator apps:** Windows hides their keys from the hook, so letters would land in the app.
  `start` refuses them before anything is shown.
- **Covered windows:** the taskbar counts as visible behind a full-screen app. Elements outside the
  active window must pass `desktop::is_on_top`.
- **Privacy:** element names can be private. Never write them to the log; only `--dump` prints them.
- **Extra windows:** the active window's hints wait at most 60 ms (`GRACE`) for the others.
- **Opened menus:** nothing is shown and no keys are captured until the menu is found, so a click
  that opens nothing never swallows typing.
- **OCR:** hide the overlay first, or our own hints get read.
- **Dependencies:** only `windows`, plus `webview2-com` for the settings window. Ask before adding
  another.
