# wJump

Click anything on a Windows screen with the keyboard.

## Install

Download `wjump.exe` from [Releases](https://github.com/ostrovskyid/wJump/releases), put it in a
folder where it can stay, and start it. There is no installer. It needs 64-bit Windows and is
developed on Windows 11. If there is no release yet, build it as described below.

The exe is not signed, so Windows may show "Windows protected your PC". To check the download,
compare `Get-FileHash wjump.exe` with the `.sha256` file next to it, then choose
*More info > Run anyway*.

To remove it: turn off *Start with Windows* in the settings, quit it from the icon next to the
clock, then delete the exe and `%APPDATA%\wJump` and `%LOCALAPPDATA%\wJump`.

## Use

Press `Ctrl+;`, then type the letters shown on the item you want.

| Key | Effect |
|---|---|
| label | click |
| `Ctrl` + last letter | double-click |
| `Shift` + last letter | right-click |
| `Tab` | switch: click, double-click, right-click, drag (type the start, then the end) |
| `/` | search by name, also in closed classic menus; arrows choose, `Enter` clicks |
| `Space` | read the text on the screen and put hints on it |
| `Backspace` / `Esc` | undo a letter / cancel |

When a hint opens a menu, its items get hints by themselves. The same happens after a right-click.

Press `Ctrl+Shift+;` to scroll: `J` `K` lines, `D` `U` pages, `H` `L` sideways, `G` top,
`Shift+G` end, `Esc` to stop.

## Settings

Click the wJump icon next to the clock, or start wJump a second time. You can change the hotkeys,
hint letters, size, colors and where to look, and export or import everything as a file.

Settings are kept in `%APPDATA%\wJump\config.ini`, plain `name = value` lines. Wrong values are
reported and replaced by defaults. The window needs Microsoft Edge WebView2, which is part of
Windows 11.

## Build

```
cargo build --release
target\release\wjump.exe            run in the background
target\release\wjump.exe --settings open the settings
target\release\wjump.exe --quit     stop it
target\release\wjump.exe --help     all options
```

GitHub Actions runs the tests and builds the exe on every push to `main`. To publish a release, set
the version in `Cargo.toml`, commit, then push a tag with the same version:

```
git tag v0.1.0
git push origin v0.1.0
```

Tests: `cargo test`, `node tests/settings.mjs`, then `pwsh tests/e2e.ps1` (takes over keyboard and
mouse for about half a minute).

Apps running as administrator can only be clicked if wJump runs as administrator too.

See [PLAN.md](PLAN.md) for what is left. Notes for contributors are in [CLAUDE.md](CLAUDE.md).

## License

[MIT](LICENSE)
