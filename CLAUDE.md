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
pwsh tests/e2e.ps1                # real hotkey, keys and clicks in a test window
target\release\wjump.exe --log FILE       # run with a log (timings, actions)
target\release\wjump.exe --scan HWND 5    # time 5 scans of a window
target\release\wjump.exe --dump HWND      # list hint, name, type, position
target\release\wjump.exe --quit
```

- If `cargo` is not found, the shell predates the install: add `%USERPROFILE%\.cargo\bin` to PATH.
- Run `--quit` before a release build and before the e2e test: a running exe is locked, and
  only one instance is allowed.
- The e2e test takes over keyboard and mouse for a few seconds. Tell the user before running it.
- The release exe is a windowed program. PowerShell only waits for it and captures its output
  when it is piped: `wjump.exe --dump $h | ForEach-Object { $_ }`.

## Structure

hotkey -> `scanner` (worker thread) -> `Vec<Element>` -> mode -> `Action`

| File | Role |
|---|---|
| `src/model.rs` | `Element`, `Rect`, `Action`, dedup. No Windows code |
| `src/hints.rs` | labels, key handling, badge placement. No Windows code |
| `src/scanner.rs` | finds elements through UI Automation |
| `src/strategy.rs` | picks full scan or skip-hidden scan per browser window. No Windows code |
| `src/keyboard.rs` | keyboard hook, installed only while hints are showing |
| `src/overlay.rs` | the window that draws the badges |
| `src/action.rs` | mouse input |
| `src/app.rs` | message loop and session state |

A new mode (search) belongs next to `hints.rs`: pure logic with unit tests.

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
- **Privacy:** element names can be private. Never write them to the log; only `--dump` prints them.
- **Dependencies:** only the `windows` crate. Ask before adding another.
