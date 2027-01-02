# wJump plan

**Goal:** use a Windows PC with only the keyboard. Small, instant, and nothing extra.

A feature gets in only if it replaces reaching for the mouse. Speed comes before features.

## Where we are

All stages are written. 155 unit tests, 41 checks of the settings window and the checks of
`tests/e2e.ps1` with real keys and clicks pass (2026-12-24).

Items still marked "(written)" have not been tried on a real desktop yet.

Measured on 2026-12-23 (`--scan`, release build, warm runs):

| Window | Elements | Scan |
|---|---|---|
| Claude app | 114 | ~75 ms |
| Chrome | 277 | ~250 ms |
| File Explorer | 112 | ~190 ms |
| VS Code | 153 | ~90 ms |

The exe is about 950 KB. It uses about 18 MB of memory while running.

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
- [x] Telegram, Warp, Raycast: checked with their windows open. Superhuman is not installed here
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
- [x] Look of the hints and the search bar: themes, colors, fonts, size, position, corners, opacity
- [x] Modern themes, smooth corners, borders, shadows, spacing, key caps, small letters, outlines; only the background is see-through

## 6. More ways to act

- [x] Scroll mode with its own hotkey: `j`/`k`, half pages, top and end
- [x] Drag: `Tab` to drag, then the start hint and the end hint
- [x] Hints again by themselves when a hint opens a menu, or after a right-click. Only the
      new items get them
- [x] OCR: automatic when a window has nothing to click, or on demand with `Space`

## 7. Leader key and windows

- [x] Leader key, `Ctrl+Space` by default, then one or two letters for an action
- [x] A panel lists the keys that can follow
- [ ] (written) The leader and the action keys can be changed in the settings
- [x] Focus the window to the left, below, above or right: `w`, then `h` `j` `k` `l`
- [x] Snap, maximize, minimize and close windows
- [x] Window switcher, `Ctrl+'`: a letter per window that stays the same; twice for the previous one
- [x] Window marks: tag a window with a letter, jump back with `'` and that letter

**Done when** switching and arranging windows needs no mouse and no `Alt+Tab` hunting.

## 8. Command palette

- [x] Leader, `p`: find open windows, wJump actions and entries of closed classic menus by name

**Done when** any open window is reached by typing 2-4 letters of its name.

## 9. More to do with hints

- [x] Copy an item's text: leader, `y`, hint
- [x] Hover and middle-click
- [x] Click several items in a row without pressing the hotkey again
- [x] Select and copy text: leader, `v`, hint of the first word, hint of the last word

**Done when** text can be copied out of an app without the mouse.

## 10. Mouse mode

- [x] Leader, `m`: move the pointer with `h` `j` `k` `l`, in small and large steps; click and drag

**Done when** a map or drawing, where nothing can get a hint, can be used.

## 11. Per-app rules

- [x] Turn wJump off in chosen apps, so its hotkeys reach the app (games, remote desktops)
- [ ] (written) Give an app its own values for some settings

## 12. Everyday gaps

- [x] Go to a text field: leader, `i`; hints only if there are several
- [x] Repeat the last action on the same item: leader, `.`
- [x] Quarters, thirds, center
- [ ] (written) Move to the other screen

**Done when** filling in a form or clicking "Next" again and again needs no hints.

## 13. Virtual desktops

- [x] Go to the desktop on the left or right, or by number: leader, `d`
- [x] Take the active window along (the move itself is tested on a real second desktop)
- [ ] (written) Make a new desktop, close the current one
- [ ] (written) The palette finds windows on other desktops

**Done when** desktops are used without `Win+Tab`.

## 14. Help

- [x] `?` shows every key on one screen, as they are set; any key goes back

## 15. CapsLock layer

Replaces an AutoHotkey script. Off by default.

- [x] Hold CapsLock: arrows, F1-F12, Enter, Ctrl+W and more; tap it for Esc
- [x] Every key can be changed in the settings
- [x] Google the selected text, and put the clipboard back
- [ ] (written) Insert + CapsLock is the usual CapsLock

## 16. Better search

Replaces Fluent Search. Raycast stays for apps, files and the clipboard until stages 33 to 38.

- [x] Fuzzy in every search: parts of words in any order, or letters left out (about 1 ms for 1500 names)
- [x] Browser tabs in the window search, also of minimized windows. Tried in Chrome (about 60 ms a window)
- [ ] (written) The same in Edge and Firefox

## 17. Fewer detours

- [x] An item keeps its letters, also after a restart
- [x] Fix text typed in the wrong keyboard layout: leader, `t`, or CapsLock + `t`
- [x] Grid for places without hints: leader, `g`
- [x] Copy the address of a link: leader, `l`
- [x] Own sequences of keys, text and clicks after the leader key
- [x] Arrows everywhere: from hints they go on in the app, such as an open menu; in wJump's own lists they choose
- [x] Optional: letters over hints search at once, and Shift chooses a hint
- [x] Search in the settings that knows other words, set keys and typing mistakes
- [x] Every search finds what was typed in the wrong keyboard layout
- [x] `Ctrl` + hint opens a link of a browser in a new tab
- [x] Hints on notifications: leader, `n`
- [x] Select text by line, by the first two letters, or with a hint on every word
- [x] Hints above or beside items where the screen is empty; smaller ones where it is crowded
- [x] Turning the wheel closes hints, as they no longer fit
- [x] Switch between scroll areas while scrolling: `Tab` or the number shown on one
- [x] Put the cursor at any word: leader, `a`
- [x] Google the text that is chosen, or replace it: leader, `q` and `e`
- [x] Move and resize a window in steps: leader, `w`, `r`
- [ ] (written) Mark administrator windows in the switcher and the palette
- [x] Go back to the last window or text field: leader, `o`
- [x] Save where all windows are under a letter and put them back: leader, `w`, `S` and `w`
- [x] Give an item a key of its own: leader, `k`
- [x] File Explorer: read only the folders in view (about 40% less time in a large folder, same items)

**Done when** the letters of the buttons used every day are known by heart.

## 18. Tutor

A practice window, like vimtutor. Decided 2026-12-27.

- [x] Training: it asks for an action, you press its keys. New ones are shown first; what is wrong or slow comes up more often
- [x] Lessons where wJump is used on harmless things: hints, names, text, scrolling, items, windows, layouts, CapsLock layer
- [x] With the keys as they are set. Progress is in `config.training`
- [x] Opened from the tray icon, the palette, or with `--tutor`; a process of its own, so wJump stays small

## 19. Look and small gaps

Decided 2026-12-27.

- [x] Smooth corners and shadows, 13 themes, more settings for the look
- [x] Close windows from the switcher, the list stays: `Shift` + letter
- [x] Icons that the taskbar hides: leader, `u`
- [x] Copy the login code in a notification: leader, `C`
- [x] Volume and music: leader, `j`

## 20. Notifications, windows together, text from anywhere

Decided 2026-12-27.

- [x] The list of the last notifications with hints: leader, `H`. `C` looks for the code there too
- [x] Alt+Tab opens our window list, off by default. The one of Windows can't have letters: nothing in it can be read,
      it is above every other window, and Windows gives its hotkey to nobody. So this needs a keyboard hook
- [x] The layouts of Windows: leader, `w`, `z`. Windows puts numbers on them itself
- [x] Send a window to another desktop from the switcher: number, letter
- [x] Copy the text of a part of the screen: leader, `Y`
- [x] Two windows side by side: leader, `w`, `v`
- [x] What shows up under the mouse gets hints: leader, `h`
- [x] Drag to another window: leader, `D`
- [x] Keep a window on top: leader, `w`, `t`
- [x] Lessons and training for all of it

## Stage 21: everything with the mouse too

Decided 2026-12-27.

- [x] Hints, rows, matches, windows, parts of the grid and the keys in a line of help can be clicked
- [x] The wheel goes through lists, a click next to a list closes it
- [x] Hints don't take a resting mouse from the app
- [x] The list after the leader key gets columns where it does not fit on the screen

## Stage 22: small things that save time

Decided 2026-12-28.

- [x] Selecting text works also when another program, such as Grammarly, puts a window over the text at that moment
- [x] The end-to-end test can run only some parts
- [x] The commands used most come first after the leader key
- [x] A hint can be dragged with the mouse
- [x] Hold `'` to look under the hints
- [x] The tutor shows commands that are not used, and what they are good for

## Stage 23: the apps used every day

Decided 2026-12-28.

- [x] Telegram, Raycast and Warp checked. What only holds other items gets no hint any more (Telegram: 48 -> 34)
- [x] Note a hint that is missing or wrong: leader, `R`. Without names, in `config.reports`
- [x] Tips in the tutor also about hints, scrolling and the list of windows: their hotkeys are counted
- [x] Click something, also in another window, and come back: leader, `O`
- [x] Hints in one part of the window: leader, `F`

Warp shows nothing to other programs, so its text is read. Its buttons without text can't have hints; the grid reaches them.

## Stage 24: recording sequences

Decided 2026-12-28.

- [x] Leader, `Q` records keys, text and clicks; the settings open with the steps
- [x] Sequences can double-click and right-click

## The bar, or dock (stages 25 to 32, and 39)

Planned 2026-12-29. **Nothing of it is built until the user says so.** One slim bar that shows what wJump knows and is
used with keys. It is off by default and stands next to the taskbar of Windows, which stays as it is.

Extended 2026-12-30: the user wants it to do what the taskbar is used for (apps, open windows, tray icons, clock,
extensions), but tiny and for the keyboard. The taskbar can then hide itself; whether it goes for good is stage 32.

```
1 Edge  2 Warp  3 Code  4 Telegram      ● ○ ○      REC  CAPS     x Mail  z Work   CPU 12  RAM 58   EN   14:32
```

It is made of parts. The settings say which ones, in what order, and on which side:

```
dock_left   = apps, windows
dock_middle = desktops
dock_right  = status, buttons, extensions, tray, language, date, clock
```

| Part | Shows | Stage |
|---|---|---|
| `apps` | pinned apps as icons; one that is open is only shown once, with its window | 28 |
| `windows` | open windows: icon and number, the name if there is room | 25 |
| `desktops`, `language`, `date`, `clock` | the clock opens the calendar and notifications of Windows | 25 |
| `tray` | one sign with the number of icons; opened, a list with letters | 39 |
| `status`, `buttons`, `monitor` | | 26, 28, 30 |
| `extensions` | one line from each | 37 |

**Order, decided 2026-12-30: the bar comes before files (34) and clipboard history (35).** 25, 28 and 39 give a bar that
can be used all day. Then 36 and 37 for extensions, then 26, 27, 29 and 30, and the two weeks of daily use (31) with the
decision (32). After that 34, 35 and 38.

Rules for all of its stages:

- **Compact:** about 24 px high, at the top or bottom, in the colors of the theme. What has nothing to show takes no space. When
  space runs out, names shrink to numbers and buttons to letters.
- **Speed:** hints don't get slower. It is redrawn only when something changed, the clock once a minute.
- **Memory:** 6.7 MB before (2026-12-29), below 10 MB with the bar itself. The control panel and the monitor are measured
  on their own.
- **Each part can be switched off,** and then costs nothing.
- **Focus:** the bar never takes it, or open menus would close. Only a highlight moves; the app keeps the focus.
- **Privacy:** names of apps, no window titles unless the user wants them. Nothing of it goes to the log.
- **Main screen only** at first.

Keys, not final:

| Keys | |
|---|---|
| leader, `1`-`9` | go to that window. It keeps its number while it is open |
| leader, `b`, letter | as today, also for windows after the ninth. Letters alone are taken by commands |
| leader, `Tab` | walk along the bar: `h` `l` move, `Enter` opens, `Esc` leaves |
| leader, `S` | control panel |

## Stage 25: basic bar

- [x] A window of its own that reserves its strip of the screen; a setting shows it only after the leader key
- [x] Open windows with numbers, the active one highlighted
- [x] Virtual desktops, keyboard language, clock
- [x] Parts and their order come from the settings
- [x] It can hide, and comes at once when the mouse touches the edge
- [x] At the top or the bottom; windows as icons only, with app names or with titles
- [x] Walk along it with keys; everything on it can be clicked too
- [x] It hides for full-screen apps
- [x] The strip is given back when wJump quits or crashes
- [ ] Saved window layouts and snapping still fit with the strip taken

**Done when** it can stay on all day, no window lies under it, and hints are as fast as without it.

## Stage 40: small things from Smooth

Added 2026-12-31, after another look at Smooth. Only ideas: its code is GPL and wJump is MIT, so none of it is copied. Not
wanted from it: glass, animations, live previews, weather, song words, a to-do list, a calendar panel.

- [x] A window that wants the user turns amber on the dock, also the dot of its desktop. Leader, `W` goes to the last one
- [x] A wrong, swapped or extra letter in the search still finds the name, if nothing else matches well
- [x] Leader, `T` shows the hidden taskbar until it is pressed again
- A line under open apps and rings for processor and memory are now part of stage 41; rounded groups are not wanted

## Stage 26: status

One part of the dock that shows what matters now, and takes no space otherwise. The most important one if there are
several; one key does what it is for.

- [x] Recording: stop it. wJump is off in this app. CapsLock is on: turn it off
- [x] A login code: copy it. Music: pause it. The microphone is in use: go to that app
- [x] A timer: stop it

Left out: the mode and the keys typed so far. They are on the screen already, and drawing the dock for each key would cost
time while hints show.

## Stage 27: the palette in the bar

- [x] After the leader key the commands drop down from the bar; single letters work as before
- [x] Leader, `p` turns the bar into the search field for windows, tabs and actions
- [x] With the bar off, both look as they do today

It is a setting (`list_place`), as the middle of the screen was wanted for these lists before.

## Stage 28: pinned apps and own buttons

- [x] Pinned apps with their icons, from the list of the launcher. The same key goes to the app or starts it
- [x] Sequences, window layouts and commands, chosen in the settings, each with its letter
- [x] Pinned apps and windows can be sorted, with keys and by dragging
- [x] Shortcuts straight to a desktop (`desktop_keys`), off by default as apps use Alt and a number, too

## Stage 29: control panel

A letter selects a line, `h` `l` turn it down or up, a number sets it exactly. Leader, `J`.

- [x] Volume, also of each app; microphone; music; battery; dark mode
- [x] Brightness, Wi-Fi and Bluetooth, where the hardware allows it
- [x] Sound output and night light switch at once (asked for 2027-01-02). Undocumented, so they open the page of Windows if that fails
- [x] Tiles and sliders, each with a letter, for keys, clicks, dragging and the wheel (asked for 2027-01-02)
- [x] Power mode, and quiet: do not disturb
- [x] Screenshot, pick a color, cast, accessibility (2027-01-02)
- [ ] Switching between two sound outputs, tried on a PC that has two

## Stage 42: the day

Asked for 2027-01-02, after the right side of Smooth. Leader, `E`, or a click on the clock. Panels opened with a click are next to it.

- [x] What plays, with cover and place; a timer, and 25 minutes without notifications
- [x] Things to do, with a reminder if they have a time; the month; the last three things copied
- [x] The wheel of a touchpad changes the volume in the direction of the fingers

**Left out:** appointments and a list of notifications inside it. Windows gives both only to apps with a package of their own.

## Stage 30: resource monitor and timer

- [x] Processor and memory on the bar, amber when high. Read every 2-3 seconds, not while the bar is hidden or the
      screen is locked
- [x] Opened: also disk, network, battery and the five heaviest apps. Closing one asks first
- [x] `timer 10` in the palette, with the time left on the bar

**Done when** the cost at rest is measured, with the monitor on and off. Measured 2026-12-31 over 12 s each: 0-16 ms of the
processor either way, 9.7 MB without and 9.3 MB with it, so no difference that can be seen.

## Stage 41: a modern look

Built 2026-12-31 for the dock and the lists. Small parts and nothing that is not needed, with the calm look of Smooth. Its code is
not used, only the idea.

- [x] Dock: one full bar from edge to edge, as today. No groups or pills, the user doesn't like them (2026-12-31). Modern
      through even spacing, quieter text for what matters less, a thin line at its edge, a short line under open apps in the
      accent color for the active one, and small rings for processor and memory
- [x] Lists: more room, softer corners, keys in small boxes, the chosen line rounded and inside the edge, columns in line
- [x] One accent color and one quieter color for text on dock and lists. A dark and a light theme
- [ ] The same in settings and tutor. They follow Windows' dark or light mode for now
- [x] Everything is a setting. The look from before is `dock_style = classic` and a Classic theme

Left out: glass, animations, shadows that move. **Done when** a list opens as fast as before, and memory is the same. Memory: 9.6-10.0 MB, 9.4 MB before.

## Stage 31: daily use

- [ ] One or two weeks next to the taskbar; fix what annoys

## Stage 32: decide about the taskbar

The user is not sure about replacing it, and surely not before stage 31. In three steps, each can be undone:

1. The taskbar stays, the bar is above it
2. The taskbar hides itself, with the setting Windows has for it. Probably enough
3. wJump hides it completely. Needs way B for the tray icons, and a sure way to bring the taskbar back after a crash

The user asked for the third one on 2026-12-31, ahead of the order:

- [x] `hide_taskbar`, off by default. It is back when wJump quits or crashes; a small process of its own waits for that
- [x] Its hidden icons still open with leader, `u`. A list of all icons is stage 39
- [x] It stays hidden: gone at once when Windows shows it, and see-through meanwhile. Its icons are clicked without it being seen

**Later, maybe:** the number of notifications and login codes all the time (needs a constant watch, so measure first),
several screens.

**Left out:** weather, Start menu, to-dos, live previews of windows. An extension (stage 37) can show some of them.

## Stage 39: tray icons

Built after stage 28. **First a trial of a day, as this is the uncertain part:** Windows has no official way to list the
tray icons of other apps.

| Way | Good | Bad |
|---|---|---|
| A. Ask the taskbar through UI Automation, as the hints for hidden icons do now | mostly built, no risk for the taskbar | opens the list of Windows for hidden icons; needs the taskbar; may not work while that is hidden |
| B. Receive what apps tell the taskbar, and pass it on | real icons, always current, works without the taskbar | undocumented, an update of Windows can break it; a mistake can lose icons until Explorer restarts |

A comes first. B is only tried if A is too slow or shows too much, and only as a setting of its own.

- [x] Trial: A finds all icons, hidden ones about 50 ms after Windows' list opens. With a hidden taskbar it takes about 1.4 s
- [x] A letter on each icon in place, instead of a list of our own: the pictures say more than the names. With `Shift` its menu,
  which gets hints
- [x] Icons the user picks are on the dock (`dock_tray`)
- [x] Read when asked for, never all the time. Names of icons can be private: not in the log
- [x] Network, volume and battery open the quick settings of Windows. The mouse wheel changes the volume. Windows tells about
  changes; only the strength of Wi-Fi is asked for every 30 seconds

Asked for on 2026-12-31, in the same step:

- [x] A menu for apps and windows on the dock, by right-click and `Shift` with the number
- [x] A drawn dock in the settings, asked for on 2027-01-02: parts are dragged to where they should be, or moved with keys
- [ ] Maybe: the recent files that the taskbar shows in its menu. Windows has no official way to read those of other apps

**Done when** a week goes by without reaching for the tray icons of Windows.

## The launcher and extensions (stages 33 to 38)

Planned 2026-12-30. **Each stage is built when the user says so.** It replaces Raycast, which reserved about 890 MB
here with all its processes (Node and WebView2 are most of it). wJump reserves 3 to 7 MB.

One field for everything: apps, files, windows, tabs, commands, clipboard, extensions. It is the palette of today with more
to find, so it looks and works the same, and stage 27 can put it into the bar.

The launcher needs nothing from the bar. Stage 33 is built; the bar comes next, and the order of all stages is written there.
Small icons of the apps come before all of it, as every list uses them.

- [x] Small icons of the apps in the window switcher, the palette and the list of marked windows (2026-12-30)

Rules for all of its stages:

- **Speed:** the field is there within 50 ms, and each key shows its results within 10 ms. What takes longer (files,
  extensions) is added below when found and never moves the line that is chosen.
- **Memory:** below 15 MB at rest with launcher and bar. No browser engine, no Node, no index of our own.
- **Focus:** as with the palette, the app keeps it, so a chosen text can be pasted right there.
- **Privacy:** nothing that is typed, found or copied goes to the log. wJump itself never uses the internet; an extension may.
- **Raycast stays installed** until stage 38 is done.

## Stage 33: apps

Built 2026-12-30. `Ctrl+Shift+Space`, or leader, `Shift+A`.

- [x] A shortcut of its own opens the field; leader, `p` finds the same
- [x] All apps, also from the Store. Reading the list took 0.8 s (186 apps), so it is read in the background and kept
- [x] `Shift+Enter` starts an open app once more
- [x] `Enter` switches to an app that is open
- [x] It opens with the three last used and the favorites. The letters typed for something before bring it to the top
- [x] The letters it learned count in every keyboard layout
- [x] In the middle of the screen, with a longer list than the search has (`launch_rows`, 15). So are all lists to choose
      from: windows, actions, the leader key, marks and layouts
- [x] A tap on the Win key opens it, off by default
- [x] Show in File Explorer
- [ ] Start as administrator. Built, not tried: Windows asks on a screen that no test can reach
- [x] Settings pages of Windows; lock, sleep, sign out, restart, shut down (the last three ask first). The power actions
      themselves were not carried out in a test

Measured: opens in 15-33 ms with 305 entries. Memory at rest 8.5 MB as before, 13-14 MB after use, and it stays there.

**Done when** any app starts with 2-4 letters, and memory is measured before and after.

## Stage 34: files, links and sums

- [x] Files and folders through the index of Windows, which runs anyway (5-35 ms a search, 73 ms the first one). It knows
      only the folders Windows was told to index
- [x] Open, show in File Explorer, copy the path, open the folder in a terminal; newest downloads
- [x] Links with a gap, such as `g rust` for a web search. The user adds their own in the settings
- [x] Sums and units; `Enter` copies the result. No currencies, they need the internet

Measured 2026-12-31: the list opens in 24-39 ms. 13.0 MB after searching for files, 11.7 MB after only opening the list.

## Stage 35: clipboard history

- [x] Texts, links and files, searchable; `Enter` pastes into the app that is active
- [x] Pictures, kept on the disk and not in memory
- [x] Never kept: what an app marks as private (password managers do), what wJump copies for its own work, and apps the
      user excludes
- [x] Off until switched on. Has a limit in number and days, is encrypted on the disk, and is cleared with one command
- [x] Snippets: texts the user saved under a name

**Done when** a test shows that a text marked as private is never kept.

Done 2026-12-31: a unit test and a test with real keys show it. Idle memory is the same with the history on (8.6 to 8.8 MB). Not tried:
pasting a kept picture into another app.

## Stage 36: extensions for the launcher

Built 2026-12-31. An extension is a folder with a small settings file and any program or script. wJump starts it when needed,
reads lines from it and shows them. Afterwards it is gone, so it costs no memory at rest. The format is in the README.

- [x] Kinds: do something and close; a list to choose from; a text to read. A line has a title, a detail and two actions
- [x] What is typed or selected can be handed over, as text on its input and never as part of a command line
- [x] One that is slow or hangs never blocks the field; it is stopped when the field closes
- [x] Runs with all rights of the user, so a new or changed one starts only after the user agreed to it in the settings
- [ ] Keys for a service in the Credential Manager of Windows. Left until an extension needs one: `gh` keeps its own
- [x] It can get a letter after the leader key and be a step of a sequence: `run "folder"`
- [x] First ones, as examples: keep the PC awake, close a process, GitHub through `gh`, sessions of Claude Code

Raycast's own extensions can't run: they are written for Node and React, which is where the memory goes. There is no store;
an extension is copied into the folder.

## Stage 37: extensions for the dock

Built 2026-12-31. The same folder and file, with `bar = program` and `every = 60s`, and `extensions` as a part of the dock.

- [x] The program prints one line for the dock: text, and a color. A click starts the extension or opens its list
- [x] No more often than every 5 seconds; not while the dock is hidden or the screen is locked. One that fails three times
      is paused and says so
- [x] The settings show what each one costs: time per run, and how often
- [x] First ones: unread GitHub notifications, PC kept awake
- [ ] Next event of the calendar. Needs a way to the calendar: repeated events make a calendar file hard to read right

## Stage 38: without Raycast

- [ ] One or two weeks with Raycast closed; write down each time it is missed
- [ ] The user decides about removing it. wJump doesn't touch it

**Left out:** a store, AI chat of our own, notes, sync, themes for extensions, running Raycast's extensions.

**For every new stage:** compare scan time and idle memory before and after. The keyboard hook stays
installed only while wJump is waiting for keys.

## Not planned

Only if a real need shows up: zoom, animations, statistics, Vim editing in every app.

**Windows only for now** (decided 2026-12-23). No cross-platform layer until a second system is wanted.

