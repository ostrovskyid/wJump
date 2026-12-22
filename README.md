# wJump

Click anything on a Windows screen with the keyboard. Prototype.

Press `Ctrl+;`, then type the letters shown on the item you want.

| Key | Effect |
|---|---|
| label | click |
| `Ctrl` + last letter | double-click |
| `Shift` + last letter | right-click |
| `Tab` | switch the default: click, double-click, right-click |
| `Backspace` / `Esc` | undo a letter / cancel |

```
cargo build --release
target\release\wjump.exe            run in the background
target\release\wjump.exe --quit     stop it
target\release\wjump.exe --scan HWND [N]   time N scans of a window
target\release\wjump.exe --dump HWND       list what was found in a window
```

Tests: `cargo test`, then `pwsh tests/e2e.ps1` (takes over keyboard and mouse for a few seconds).

Not done yet: see [PLAN.md](PLAN.md). Notes for contributors are in [CLAUDE.md](CLAUDE.md).
