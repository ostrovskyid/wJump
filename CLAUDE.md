# wJump

Windows tool: press `Ctrl+;`, type the hint shown on an item, and it gets clicked.
The user chose to build this instead of using neru because they want **only the needed
functions, lightweight and very fast**. Do not add features outside [PLAN.md](PLAN.md)
without asking. **Windows only for now**: no cross-platform abstractions. Work through its stages in order and tick items off when they are verified.

## Commands

```powershell
cargo test                        # unit tests (pure logic)
cargo test -- --ignored           # moves a window of its own between two real virtual desktops
cargo clippy --all-targets        # keep it free of warnings
cargo build --release             # target\release\wjump.exe
node tests/settings.mjs           # real settings window, own config; no keyboard or mouse needed
node tests/tutor.mjs              # real tutor window, the same way. Not both at once, nor with a tutor open
pwsh tests/e2e.ps1 -Only mouse,words   # real hotkey, keys and clicks in a test window; only these parts
pwsh tests/e2e.ps1 -Parts         # names of all parts
pwsh tests/e2e.ps1 -Only screens -Sharp   # needs two screens; -Other runs other parts on the second one
target\release\wjump.exe --settings       # settings window (--config FILE for another file)
target\release\wjump.exe --tutor         # lessons and training
target\release\wjump.exe --log FILE       # run with a log (timings, actions)
target\release\wjump.exe --scan HWND 5    # time 5 scans of a window
target\release\wjump.exe --dump HWND      # list hint, name, type, position
target\release\wjump.exe --inputs HWND    # text fields, with timing
target\release\wjump.exe --links HWND     # addresses of links, with timing
target\release\wjump.exe --menus HWND     # entries of closed classic menus
target\release\wjump.exe --tabs HWND      # tabs of a browser window, with timing
target\release\wjump.exe --apps           # apps for the launcher, with timing
target\release\wjump.exe --files TEXT     # time a search for files, without their names
target\release\wjump.exe --controls       # what the control panel shows, with timing
target\release\wjump.exe --ocr HWND       # text read from a window, with timing
target\release\wjump.exe --quit
```

- If `cargo` is not found, the shell predates the install: add `%USERPROFILE%\.cargo\bin` to PATH.
- Run `--quit` before a release build and before the e2e test: a running exe is locked, and
  only one instance is allowed.
- The e2e test takes over keyboard and mouse for about five minutes. Don't run all of it for every change, only the
  parts that cover what changed (`-Only`). A part is a `#region` and must not need anything from another one. Tell the user before running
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
| `src/letters.rs` | remembers which letters an item had, by checksum. No Windows code |
| `src/scanner.rs` | finds elements through UI Automation |
| `src/strategy.rs` | picks full scan or skip-hidden scan per browser window. No Windows code |
| `src/opened.rs` | which items appeared after a click that opened a menu. No Windows code |
| `src/commands.rs` | what can follow the leader key: one table for leader, palette and settings. No Windows code |
| `src/usage.rs` | how often each command was used, for the order after the leader key and the tips in the tutor. No Windows code |
| `src/report.rs` | what is noted about a hint that is missing or wrong. No Windows code |
| `src/repeat.rs` | the last action, and finding its item again. No Windows code |
| `src/help.rs` | the cheat sheet on `?`, built from the settings. No Windows code |
| `src/history.rs`, `src/places.rs` | going back to the last window or text field: the order, and the thread that does it. The first has no Windows code |
| `src/apps.rs` | list of installed apps, which of them are open, starting them, power |
| `src/launcher.rs` | what the launcher has besides apps, and what comes first when it opens. No Windows code |
| `src/habits.rs` | what was started: how often, when last, with which letters. No Windows code |
| `src/dock.rs` | the dock: what is on it, numbers of windows, places, walking along it. No Windows code |
| `src/dock_window.rs` | its window: the strip of the screen, what changed, drawing |
| `src/controls.rs`, `src/controls_host.rs` | the control panel: its tiles, sliders, their places and keys, and the threads that read and set them. The first has no Windows code |
| `src/board.rs` | panels of tiles, sliders and lines: where each goes. Used by the control panel and the day. No Windows code |
| `src/today.rs`, `src/today_host.rs` | the panel for the day: keys, things to do, month; and the thread that reads what plays. The first has no Windows code |
| `src/night_light.rs` | the value in which Windows keeps its night light. No Windows code |
| `src/load.rs`, `src/load_host.rs` | processor and memory for the dock, and the list of the heaviest apps with its thread. The first has no Windows code |
| `src/signs.rs`, `src/signs_host.rs` | network, volume and battery on the dock: their pictures, and the thread that Windows tells about changes. The first has no Windows code |
| `src/timer.rs` | what `timer 10 tea` means, and how the time left is shown. No Windows code |
| `src/sums.rs` | sums and units typed in the launcher. No Windows code |
| `src/links.rs` | links with a gap for what is typed. No Windows code |
| `src/find_files.rs` | files for the launcher from the index of Windows, on a thread that lives as long as the list |
| `src/copied.rs`, `src/copied_host.rs` | clipboard history and snippets: what is kept and for how long, and the thread that reads, encrypts and pastes. The first has no Windows code |
| `src/dock_menu.rs` | the menu of an app or window on the dock. No Windows code |
| `src/tray_icons.rs` | icons next to the clock: which one a name means, and its program |
| `src/now.rs`, `src/now_host.rs` | the status on the dock: what comes first, and the thread that watches microphone, players and notifications. The first has no Windows code |
| `src/extension.rs` | extensions: `extension.ini`, the lines a program prints, which ones are allowed. No Windows code |
| `src/extension_host.rs` | finds, checks and runs them; the lines for the dock |
| `extensions/` | examples, built into the exe. For Windows PowerShell, in ASCII |
| `src/scenes.rs` | saved window layouts, and which open window is which. No Windows code |
| `src/switcher.rs` | list of open windows and their letters. No Windows code |
| `src/codes.rs` | finds a login code in the texts of a notification. No Windows code |
| `src/arrange.rs`, `src/mouse.rs`, `src/grid.rs`, `src/adjust.rs` | window geometry; keys of mouse mode, of the grid and for moving a window. No Windows code |
| `src/select.rs` | choosing text to copy, Google or replace, or a place for the cursor: by line, first letters or word. No Windows code |
| `src/picture.rs` | pixels of the screen, and whether a place is empty |
| `src/sequence.rs` | the user's own key sequences: parsing, and which item a name means. No Windows code |
| `src/record.rs` | turns keys and clicks into the steps of a sequence. No Windows code |
| `src/record_hook.rs` | sees keys and clicks while the user records, on threads of its own |
| `src/layouts.rs` | what a text would be in another keyboard layout. No Windows code |
| `src/retype.rs` | fixes the selected text with it |
| `src/clipboard.rs` | copies the selected text and puts the clipboard back |
| `src/keyboard.rs` | keyboard hook, installed only while hints are showing |
| `src/alt_tab.rs` | hook that takes Alt+Tab, on its own thread, only while the user wants that |
| `src/win_tap.rs` | hook that takes a tap on the Win key, on its own thread, only while the user wants that |
| `src/layer.rs` | the CapsLock layer: what keys do while it is held. No Windows code |
| `src/layer_hook.rs` | its keyboard hook, on its own thread, only while the layer is on |
| `src/google.rs` | looks up the selected text |
| `src/overlay.rs` | the window that draws the badges, and what of it was clicked |
| `src/pointer.rs` | what a click of the mouse on something of ours means, and the keys that a line of help names. No Windows code |
| `src/canvas.rs` | smooth corners, borders and shadows, in pixels. No Windows code |
| `src/input.rs` | what a key press is. No Windows code |
| `src/search.rs`, `src/scroll.rs` | the search and scroll modes. No Windows code |
| `src/config.rs` | settings: parsing, checking, writing. No Windows code |
| `src/files.rs` | where settings are stored, start with Windows |
| `src/settings.rs`, `src/settings.html` | settings window (WebView2) |
| `src/skin.rs` | colors and corners of the settings and tutor pages, made from the theme. No Windows code |
| `src/webview.rs` | the window with a local page that settings and tutor share |
| `src/training.rs` | what training asks and when, judging the keys, progress. No Windows code |
| `src/tutor.rs`, `src/tutor.html` | tutor window; the page has the lessons and watches what wJump does in it |
| `src/worker.rs` | background threads; merges the active window, taskbar and other windows |
| `src/desktop.rs` | which windows exist, what covers what, focus and snap, elevated apps |
| `src/virtual_desktop.rs` | Windows' virtual desktops: list, go, move a window |
| `src/menus.rs`, `src/ocr.rs` | closed classic menus, text on the screen |
| `src/icons.rs` | small icons of apps for the lists, on a thread of its own |
| `src/tabs.rs` | tabs of all browser windows, on a thread of its own |
| `src/taskbar.rs` | hides the taskbar of Windows and brings it back |
| `src/tray.rs` | tray icon and its menu |
| `src/action.rs` | mouse input, selecting text, clipboard |
| `src/session.rs` | what keys and scan results lead to, for a whole session. No Windows code |
| `src/app.rs` | message loop; carries out what `session.rs` decides |
| `build.rs`, `assets/` | icon and version details in the exe |

A new mode belongs next to `hints.rs`: pure logic with unit tests. A new setting goes into
`config.rs`, and into both the form and the `order` list in `settings.html`. If it changes the look,
also into `preview()` there; `overlay.rs` gets the settings through `set_look`.

## Rules that are easy to break

- **Speed:** element properties are read in one cached bulk query (`FindAllBuildCache`). Never
  read a live property per element; each one is a cross-process call. A property that is needed
  must be added to the cache request. Compare `--scan` before and after touching the scanner.
- **Skip-hidden scan:** browser windows only. In tree lists (File Explorer) a visible item can sit
  below a hidden parent and would be lost. After changing it, compare element counts, not just time.
- **Folder tree** of File Explorer (`scan_explorer`): UI Automation reads every unfolded folder, also out of view.
  So the tree is asked for the visible ones. `--dump` must give the same items in the same order as a full scan,
  or items with the same name change their letters.
- **Focus:** the overlay must never take focus, or open menus close. That is why keys come from
  a hook instead of a focused window.
- **Clicks on our own window:** the see-through parts of the overlay let the mouse through, all others take it. Every row and
  badge says what a click on it means (`pick`), and `Session::pick` does it. A line of help needs two spaces between a key
  and what it does, or `keys_in` doesn't find the key.
- **Where a click was:** `event_place` in `overlay.rs`, never `desktop::mouse()`: the mouse can already be somewhere else.
- **Resting mouse:** hints let the mouse through until the user moves it (`leaves_mouse`), or a menu that needs the mouse on
  its button would close. Before we click or scroll while something is showing, `step_aside`, or it reaches our own window.
- **Hook:** keep the callback tiny, it delays every keystroke on the system. It must also stay
  installed until swallowed keys are released, otherwise they leak into the app.
- **Message boxes** run on a thread of their own (`alert`). A box or menu on the UI thread loses the messages
  posted to that thread, such as new settings.
- **UI thread:** scans never run on it; an app can hang for seconds. Stale results are dropped
  by session id.
- **CapsLock layer:** its hook sees every key, so never lock `LAYER` while sending keys and never do slow
  work in it. Keys we send carry `OURS`, or the layer would act on them. The hook for hints asks
  `layer_hook::claims` first, because it may get a key before the layer does.
- **Keyboard layouts:** hint letters are matched by virtual key code so they work with Cyrillic
  and other layouts.
- **Clicks:** held Shift/Ctrl is released before clicking, otherwise the app sees Shift+click.
- **Administrator apps:** Windows hides their keys from the hook, so letters would land in the app.
  `start` refuses them before anything is shown.
- **Covered windows:** the taskbar counts as visible behind a full-screen app. Elements outside the
  active window must pass `desktop::is_on_top`.
- **Privacy:** element names can be private. Never write them to the log; only `--dump` prints them.
- **Hotkeys and the hook:** the key of a hotkey went down before the hook was there, so its release must
  reach Windows (`HELD`), or the hotkey works only once.
- **Drawing:** the overlay has an opacity for each pixel, and `DrawTextW` and `TextOutW` leave see-through pixels. Text goes
  only on a filled box, between `Canvas::copy` and `Canvas::finish`.
- **Empty text:** never pass an empty text to `DrawTextW`, it crashes.
- **Extra windows:** the active window's hints wait at most 60 ms (`GRACE`) for the others, 400 ms if the user wants to come
  back from the click. Windows that are covered completely are not read (`shows`).
- **Opened menus:** nothing is shown and no keys are captured until the menu is found, so a click
  that opens nothing never swallows typing.
- **Settings page:** `Alt+F4` never reaches the page, so `settings.rs` catches it while a shortcut is being
  recorded. Error texts start with the setting's name (`letters: …`); the page uses it to jump there.
- **Leader commands:** a new one goes into `COMMANDS` in `commands.rs`, `TIPS` in `usage.rs` and the list in `settings.html`
  (a test compares them).
- **Tutor:** training pauses wJump (`MSG_PAUSE`) only while its window has the focus. A key added to `scroll.rs` or
  `mouse.rs`, `grid.rs`, `adjust.rs` or `hints.rs` belongs into the lists in `training.rs`. Its file never has names the user gave (sequences).
- **Lessons:** listeners go on the window, or the scene gets hints. A task never names the words to choose in the scene.
- **Per-app rules:** `App.base` is the file, `App.config` is what applies in the current app. Hotkeys
  come from `base`.
- **Window switcher:** the list is built on the UI thread, so it may only use calls that never wait
  for an app (`GetWindowText` from another process reads a stored copy). Never add a scan to it.
- **Browser tabs:** they join the palette when found (`add_tabs`); the list never waits for them. The walk
  must not enter a page (`Document`): pages are huge and have tabs of their own. Tabs are selected by the
  element that was found, never by position.
- **Icons:** a list never waits for one: `Icons::get` answers at once, and `MSG_ICONS` draws the list again. The app is never asked
  for its icon, only the shell, by the app's id first: apps from the Store share one program. The size belongs to the key.
- **Launcher:** the list of apps takes 0.8 s to read, so it is kept (`apps::now`). An app keeps its number for as long as wJump
  runs. New apps join an open list like tabs do. In tests never choose lock, sleep, sign out, restart or shut down.
- **Win tap:** Win going up is taken and sent again after an unused key, in one go, or the Start menu would open. If sending fails,
  the real one must pass, or Win stays down.
- **Habits:** `Session::picked` says what was chosen, `habit_name` under which name it is kept. Only apps, pages and commands:
  titles of windows and tabs are private. Never log what was typed or started.
- **Dock:** never waits for an app and never gets the focus. Names of apps are asked on a thread. Windows tells us about windows
  (`SHELLHOOK`); language, desktop and time are looked at twice a second, and only a difference is drawn. Its messages arrive
  while we call Windows, so its window procedure never borrows without `try_borrow` there and only sets a timer.
  The strip must be given back (`give_back`) before its window is gone. Titles and names never go to the log.
- **Windows that want the user** (`WAITING`): Windows tells the dock when one flashes, not when it stops, so it stays until the user
  goes there. The desktop of one that isn't here is asked for on a thread.
- **Wrong letters in the search** (`slipped`) are only looked for if nothing matches well as typed, also not in another layout.
- **Status on the dock** (`now_host.rs`): only while the dock has the part. Everything is told by Windows, never polled except CapsLock.
  Codes, players and who listens never go to the log, and the code is never shown. The notes for the microphone are asked to tell
  before they are read, or a change in between is missed.
- **Signs on the dock** (`signs_host.rs`): the objects that Windows calls are never freed and only set an event, as a late call may still come.
  Names of networks are never read.
- **Drawn dock** in the settings: a new part of the dock goes into `parts` in `settings.html` (a test compares them). All changes go
  through the three text fields below it, so save, undo and errors need nothing of their own.
- **Pinned apps:** found by the name in the Start menu, as `apps::name_of` gives it for a window. They take the first numbers, so
  windows are numbered after them, whether the app is open or not. Buttons must show keys that work after the leader key.
- **Places next to the dock** need the whole screen (`screen_at`): a dock that is always shown is not in the part that `screens` gives.
- **Sorting the dock:** only `Dock::shift` changes places, for keys and mouse. A pinned app that is not open is known by its place, so
  use the `Go` it returns. `save_setting` changes one line of the user's file and nothing else.
- **Shortcuts to desktops** are taken only for desktops that exist, and counted again when another window becomes active.
- **Hidden taskbar:** the file `config.taskbar` says how it was before, for as long as it is hidden. Every way out must end in
  `restore`: quitting, shutting down, and the process `--guard-taskbar` after a crash. Windows shows it again now and then, so `look`
  runs when Windows shows it (`MSG_BAR`) and when another window becomes active, but not while the user wants to see it (`toggle`).
  While hidden it is also see-through, so a taskbar that Windows shows is never seen. Its icons need it there: `lend` shows it unseen,
  and `come_in` gives it the focus, as it then slides in without taking a strip from the windows.
  It must not go before its list of icons has closed, or that freezes and the next click misses (`closing`). `see_through` must be undone in `restore`. Tests must never leave it hidden.
- **Dock that hides:** an invisible strip of one pixel stays at the edge, so Windows tells us when the mouse is there. Never watch the
  mouse for it. While it hides nothing is drawn and no timer runs. No animation: it has to be there at once.
- **Repeat:** always finds the item again by name and type, menu entries by their path, not their number. Never click a remembered position: after
  the first click something else can be there.
- **Virtual desktops:** moving another app's window uses undocumented interfaces, called by position.
  Always ask for them by their exact id, so an unknown Windows version fails cleanly. Never guess ids.
- **Mouse button:** everything that ends mouse mode goes through `end`, so the button is never left down.
- **Many wheel turns** (`G`) are sent from a thread of their own. `SendInput` blocks for that long, and keys would get
  past the hook.
- **Scrolling:** the wheel goes to whatever is under the mouse, so `scroll::aim` keeps off areas inside the
  chosen one.
- **Letters:** a label must stay valid in `leaves(size)`, so the size changes in large steps and only when it
  has to. Each kind of scan has a set of its own, or they would push each other out. Written to the file
  after the hints are gone, never while a click is waiting. `--dump` prints the same labels.
- **Fixed keys** (`Letters::fix`): a letter that is given away starts no other label of that app, also while its item is
  not there. Only for `Find::Clickable`.
- **Going back:** the focused field is asked for in the background before a click can change
  it. In another window only the window gets the focus: its app knows the field. Never ask during a scan, that
  made hints 2.5 ms slower.
- **Window layouts:** titles are saved as checksums. They are put back on a thread
  of its own, which waits for each app so the order is right, but not for one that hangs.
- **Link addresses** are read only for `Find::Links`, with a cache request of their own.
- **Layout fix:** types the text over the selection instead of pasting it. With pasting, a slow app would get
  the old clipboard, which can be a password.
- **Sequences:** start once Shift and Ctrl are up: a key going up between mouse down and up cancels some clicks.
  An item is clicked only if exactly one has the name. Never log a step.
- **Recording:** its hooks are there only while the user records, and take nothing. They ignore what carries `OURS`, so
  `App::record` and the CapsLock layer (`layer_step`) tell what we do for the user. A new effect that ends a session is
  "left out" by itself. Never log a step. Text in password fields must stay out (`is_in_password`).
- **Recorded steps** go to the settings window in `config.recorded`, which it deletes once read.
- **Keys we send** pass the hook for hints once those are gone, also while the user still holds that key. While
  hints show they must not: the CapsLock layer sends Esc and arrows to them.
- **Typing names** (`type_names`): `type_name` in `session.rs` sees keys first and returns None for all that mean the
  same as without it. A hint that is not shown must not be clickable.
- **Settings search:** words that are not on the page go into `alsoCalled` in `settings.html`.
- **Search in other layouts:** another reading of the text only counts if nothing matches it well as typed, or short
  texts would find unrelated names. The layouts are read once and kept (`retype::Installed`).
- **Notifications:** `EnumWindows` leaves their windows out. They close by themselves, so a click there first checks
  that one is still at that place (`is_gone`), or it would reach what is behind. Windows shows them above our
  overlay, so their hints are in a list next to them (`notification_items`). A button there leaves the taskbar with the
  focus, so `go_back` returns it.
- **Login codes** are private: never in the log or a message. A code needs a word such as "code" near it, or any number
  would be copied.
- **List of the last notifications** (`Find::History`): `Win+N` opens it and gives it the focus. Only `Esc` closes it, giving
  another window the focus does not. It is above our overlay, so all our lists go next to it (`clear_of_history`). It counts as
  open only while it has the focus: after `Esc` it stays visible for a moment.
- **Win and a key** (`with_win`): Shift that is still held is not pressed again after it. If the user let go of it just then, it
  would stay down.
- **Alt+Tab** and a switcher hotkey with Alt share `hold_alt`: let go of Alt means "go there" only while our list is showing (`switch_now`). In tests never choose one of the
  first layouts of `Win+Z`: they can have windows of the user in them.
- **Dragging to another window** (`carry`): from the button going down until it goes up nothing may return early.
- **A part of the screen that is read** can have anything private in it. Its text is never logged.
- **Icons next to the clock** (`Find::HiddenIcons`): opening their list gives it the focus, so `watch` goes by the list being open,
  not by the active window. Nothing there is for `repeat`. Their menu belongs to any app, so it is looked for in windows that
  weren't there before (`new_windows`). A taskbar that slid off the screen has no icons: `lend` first, and not back before the click. While nobody sees it, the hints
  are a list with names. Our own icon on the dock never needs it (`is_own_icon`).
  Names of icons can be private.
- **Closing from the switcher:** `watch` takes windows out once they are gone, as one may ask to save first. The active
  window is never in the list.
- **Volume and music keys** pass the hook for hints, also our own.
- **Arrows in hints** are given to the app (`hand_over`): the hints close, and a key that is still held goes on
  repeating there. Its release must reach the app too, or the key stays down.
- **Copying a selection** uses `Ctrl+Insert`; `Ctrl+C` would stop programs in a terminal.
- **OCR:** hide the overlay first, or our own hints get read. The same goes for `Place::Beside`, which looks at the
  pixels: use `layout` only right after a scan, and `place` while something is showing.
- **Hint placement:** badges are placed for all hints of a step, then filtered by what is typed, so they stay put.
- **Selecting text:** words keep their letters when the hints of the lines come back for the last word.
- **Mouse:** Windows reports the mouse to us (`watch_mouse`) only while something is showing. Every mouse move wakes wJump then.
  A new mode that shows places on the screen belongs into `sticks_to_places` in `session.rs`.
- **Waiting before OCR** (`Picture::without_hints`) is also needed when no hints were showing: a message can have been.
- **Held Shift:** ask `SHIFT` in `keyboard.rs`, not Windows. It forgets Shift once we sent it up for a click or the wheel.
- **Keys typed ahead** stay in `Mode::Scanning` until the next hints. `wait_for` must not drop them.
- **Key of a new command:** the user may have that key in use. `make_room` then moves the new command, never theirs.
- **Google a chosen text:** the drag may select nothing and leave an older selection, which can be private.
  `search_dragged` sends only what is surely the dragged text.
- **Dragging over text** (`drag_now`): Grammarly and others put a window over a text field for some milliseconds when the mouse
  gets there, and it takes the button. So we wait until the place is quiet, and press again if it was taken. Only for text:
  a second press can open an item.
- **Looking under the hints** (`peeking`): the hook tells us when `'` goes up (`MSG_PEEKED`). Every other key shows the hints again.
- **Coming back** (`come_back`): the window and its text field are remembered before the scan (`Places::keep`), as the click
  can change both. A right-click opens a menu, so nobody comes back from that one.
- **Hints in one part** have letters of their own (`hints::labels`), never those of `Letters`, which can be long.
- **Reports** (`config.reports`) never have the name of an item, a title or a class of a page: only kinds, sizes and places.
- **Containers** (`without_containers`) get no hint. In a browser only if a click would reach an item inside anyway:
  a card there can be clicked itself. After changing it, compare `--scan` of several apps.
- **Hotkeys are counted apart** from the leader commands, or they would push all others out of the list.
- **Control panel:** its three threads (sound, apps, devices, so none waits for a slower one) live as long as `App.controls`, so whatever ends the session ends them. Lines come in parts, the slow ones
  last, so a letter belongs to a kind of line (`letter`), never to its place. Letters alone never turn Wi-Fi or Bluetooth off: with a
  Bluetooth keyboard there would be no way back. Names of apps never go to the log. Tests must put back every level they change.
- **Tiles and sliders** (`Item::Board`): `places` in `controls.rs` says where each goes, by the order in `order`. A slider follows the mouse by
  `MSG_CLICKED`, posted once until it is taken, or a second one would count as a click next to the panel. Text on a slider is drawn twice, clipped.
- **Quiet** uses an undocumented interface of Windows, by its exact id, and the power mode two calls that Windows 10 lacks: both are
  left out of the panel where they are missing. Never link `powrprof` calls directly.
- **Sound output and night light** are undocumented. Night light is written only if the value looks exactly as known (`night_light::with`), else
  its tile opens the settings. The registry that Claude's own shell sees is a private copy, so test it from a terminal of the user.
- **Wheel over a volume:** a touchpad sends many small turns, and turned around if pages follow the fingers (`follows_fingers`, `Wheel`). Lists
  keep the direction that Windows sends.
- **Panels opened with a click** go next to it (`App::clicked`), which lives until `end`. All others go where lists open.
- **Today:** the thread that reads the player ends with the panel. Titles and things to do never go to the log. No timer runs unless something
  has a time today. Focus turns quiet off again only if it turned it on (`FOCUS`). Tests never press the keys for music.
- **Load:** the dock reads two numbers every fifth tick (`measure`), and the tick stops while it hides. Processes are looked at only while
  the list is open. An app is chosen by its program, never by its place, and nothing changes while the list asks before closing.
- **Timer:** what it is for is private. Its text waits until hints are gone (`ring`).
- **Files in the launcher** come later and stay below all others (`Search::replace_last`), so they never move the chosen line. Only
  letters and digits of what is typed get into the question to the index. Names and paths never go to the log.
- **Links:** what is typed is encoded and can never choose the site. wJump only hands the address to Windows.
- **Pages** (settings, tutor) take every color of their own from the variables of `skin.rs`, never a fixed one, or it can't be read in some theme. There is
  one window for each settings file (`wJumpFile`), so tests and the user's own window don't meet.
- **Going several desktops:** one step at a time, each after the last has arrived (`step_on`). Windows drops those that come too early.
  A window that gets the focus from an empty desktop doesn't bring its desktop along, so `follow` goes there.
- **Sending the active window away** goes through `desktop::send_away`: Windows leaves the focus in it, so typing would go where nobody looks.
- **Look:** the dock is one full bar, never groups or pills. `edge` and `indent` in `overlay.rs` follow the round corners. A note with
  a tab in it is two columns. `dock_style = classic` must keep looking as before.
- **Clipboard history:** `to_keep` in `clipboard.rs` decides before anything is read whether an app marked it as private. All that wJump puts
  on the clipboard for its own work must go through `put` or `copied_selection`, so `OWN` says that the user didn't copy it. Login
  codes go through `copy_private`. Reading can wait for the app that copied, so never on the UI thread. What was copied never goes to the log.
- **Extensions** run any program, so `Program::start` compares the checksum of the folder with the allowed one before every start.
  Never start one in another way, and never put input into a command line. The settings allow the checksum the user saw.
  Their names, lines and input never go to the log. A list ends its program, with all that it started, through a job.
- **Extensions on the dock:** `dock_is_seen` has to follow every way the dock comes and goes, or programs run for nobody. A thread
  holds `SEEN` while it decides to wait, so use `wake` and never lock `SEEN` while holding `STATE`.
- **Free keys:** `x` and `z` after the leader key are left to the user's own sequences.
- **Most used commands** change only the order of the list, never a key.
- **Google in tests:** never let `e2e.ps1` select real text for it, that would be sent.
- **Dependencies:** only `windows`, plus `webview2-com` for the settings window. Ask before adding
  another.
