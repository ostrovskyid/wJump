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
| `Ctrl` + last letter | double-click; a link in a browser opens in a new tab |
| `Shift` + last letter | right-click |
| `Tab` | switch: click, double-click, right-click, drag (type the start, then the end) |
| `/` | search by name, also in closed classic menus; arrows choose, `Enter` clicks |
| `Space` | read the text on the screen and put hints on it |
| `Backspace` / `Esc` | undo a letter / cancel |

**Typing a name right away**, as in Homerow: turn on *Search as soon as you type* in the settings under
*Behavior*. Then letters search at once and `Enter` clicks the best match (`Shift+Enter` right-click,
`Ctrl+Enter` double-click). A hint is chosen with `Shift`, which only the first letter needs. Until something
is typed, all other keys work as above.

Every search also finds what you typed in the wrong keyboard layout: `ыфму` finds *Save*.

An item keeps its letters, also after a restart, so you can learn those you use often. For this wJump
keeps a file with checksums of item names, `config.letters`, next to the settings; never the names.

When a hint opens a menu, its items get hints by themselves. The same happens after a right-click.
You can also just use the arrows: the hints close, and the arrows, `Enter` and `Esc` work in the menu
as usual.

In wJump's own lists the arrows choose and `Enter` runs. `Right` and `Left` go into *Windows* and *Desktops* and back.

### Help

Press `?` while hints or any panel are showing, or `Ctrl+Space` and then `?`: every key on one screen,
as you have set them. Any key goes back to what you were doing.

### Looking under the hints

Hold `'` while hints are showing: they are hidden until you let go.

### Practising

Right-click the icon next to the clock and choose *Practise the keys*, or press `Ctrl+Space`, `p` and type `practise`.

- **Training** asks for an action and you press its keys, as you have set them. wJump is paused meanwhile, so nothing
  happens. New keys are shown first. What was wrong or slow comes up more often, the rest after 1, 2, 4, 8 and 16 days.
- **Not used lately** shows three commands you don't use, what they are good for and their keys, others every day. It starts once
  you have used ten commands, after the leader key or with their own hotkey.
- **Lessons** let you use wJump on a page made for it: hints, names, text, scrolling, items, windows,
  notifications and the CapsLock layer. Some open a small second window to practise with.

What you have learned is kept in `config.training`, next to the settings.

### CapsLock layer

Off until you turn it on in the settings. Hold CapsLock and press:

| Key | Does |
|---|---|
| `h` `j` `k` `l` or `a` `s` `w` `d` | Arrows. Add Shift to select, Ctrl to go by words |
| `1` to `=` | `F1` to `F12` |
| `Space`, `Backspace` | Enter, delete a word |
| `q`, `e` | Close the tab, close the window |
| `c`, right `Shift` | Context menu |
| `g` | Google the selected text. It is sent to Google in your browser; the clipboard is put back |
| `t` | Fix selected text that was typed in the wrong keyboard layout |

A tap on CapsLock is `Esc`, and `Insert` + CapsLock is the usual CapsLock. All keys can be changed,
for example `q=ctrl+w`. Keys go by their place on a US keyboard, so they are the same in every layout.
It does not work in apps that run as administrator, unless wJump does too.

### Switching windows

Press `Ctrl+'` for a list of open windows, the last used first. Each has a letter: press it to go
there. A window keeps its letter while it is open, and a mark you set becomes its letter. Press
`Ctrl+'` twice for the previous window. `Up`, `Down` and `Enter` work too, and `/` searches by name,
also through the tabs of all Chrome, Edge and Firefox windows.

`Shift` with a window's letter closes that window, and the list stays open for the next one.
`Shift+Enter` closes the chosen one. A window that asks whether to save stays in the list.
The window you are in is not listed; the leader key, `w`, `x` closes it.

A number and then a window's letter send that window to the virtual desktop with this number. You stay
where you are, and the list stays open.

**With Alt:** if you set a shortcut with `Alt`, such as ``Alt+` ``, it works like Alt+Tab. Hold `Alt` and press the key again to
go on in the list, with `Shift` to go back, and let go of `Alt` to switch. Letters work too while you hold `Alt`. For a list that
stays open, press the leader key, `b`.

**Alt+Tab:** Windows' own list can't get letters. If you want this list there, turn on *Alt+Tab opens this list* in the
settings under *Shortcuts*. Hold `Alt` and type a letter, or go on with `Tab` and let go of `Alt` to switch. While this is
on, wJump sees every key you press, which it otherwise does only while hints are showing.
In windows of apps that run as administrator you still get the one of Windows.

### Starting apps

Press `Ctrl+Shift+Space` (or the leader key, `Shift+A`) and type a few letters of an app. The list also finds windows, browser
tabs, pages of Windows' settings (`night light`, `bluetooth`), wJump's own commands, and lock, sleep, sign out, restart and
shut down. The last three ask first. It shows 15 results; `launch_rows` changes that. Like all lists
to choose from, it opens in the middle of the screen, or at the dock if you choose that in the settings under *Look* (`list_place = dock`).

To open it with a tap on the **Win key**, turn on *Tapping the Win key starts an app, too* in the settings under *Shortcuts*. The
Start menu still opens with `Ctrl+Esc`, or when you hold Win for a moment, and `Win+E` and all others work as always. While this
is on, wJump sees every key you press, which it otherwise does only while something of it is showing. In windows of apps that run
as administrator, Win opens the Start menu.

It learns from you. As soon as it opens, the three things you used last are on top, then your favorites, the ones you use most.
The letters you type for something bring it to the top next time. What you stop using fades away in some weeks.

| Key | On an app |
|---|---|
| `Enter` | go to its window if it is open, or start it |
| `Shift+Enter` | start it once more |
| `Ctrl+Enter` | show it in File Explorer |
| `Ctrl+Shift+Enter` | start it as administrator |

It also finds:

- **Sums and units:** `12*1.2`, `15% of 80`, `(2+3)^2`, `10 km in miles`, `20 c in f`. `Enter` copies the result. No currencies, they
  would need the internet.
- **Files and folders**, below everything else. They come from the search index of Windows, so only folders that Windows has in it
  are searched. Type `downloads` for the newest ones, or `downloads pdf`. `Enter` opens it, `Ctrl+Enter` shows it in File Explorer,
  `Shift+Enter` copies its path and `Ctrl+Shift+Enter` opens a terminal in its folder. `find_files = false` turns this off.
- **Links with a gap**, which you add in the settings under *Shortcuts*. With the first of these, `g rust` searches for rust:

```
link = g | Google | https://www.google.com/search?q=%s
link = w | Wikipedia | https://en.wikipedia.org/w/index.php?search=%s
```

What you use is kept in `config.launcher`, next to the settings, and never leaves your PC. Delete the file to start anew.

### Dock

A slim bar at the top or bottom of the main screen, with icons only or with names: the open windows with their numbers, your desktops, the keyboard language and the clock.
It is off at first; turn it on in the settings under *Dock*. It can be there all the time, and other windows make room for it; or hide
and come at once when the mouse touches the edge of the screen; or come only after the leader key. It hides while an app fills the whole screen.

| Key after the leader key | Does |
|---|---|
| `1` to `9` | go to that window, or start the pinned app. A window keeps its number for as long as it is open |
| `Tab` | walk along the dock: `H` and `L` go to the next one, `Enter` opens, `Esc` leaves |
| `Shift+1` to `Shift+9` | the menu of that window or app |
| `Tab`, then `Shift+Enter` | the menu of the one you are at |
| `Tab`, then `Shift+H` or `Shift+L` | move the window or pinned app to the left or right |

The language opens the next one, the clock and the date open the calendar and the last notifications. Everything on it can be
clicked, too. What is on it, on which side and in which order comes from the settings. There you see the dock as it will be, and
drag its parts to where you want them, or use the arrow keys with `Shift`. In the file it looks like this:

```
dock_apps    = Microsoft Edge, Telegram
dock_buttons = mute, sequence x: Mail, layout W: Work
dock_tray    = Slack, OneDrive
dock_left    = apps, windows
dock_middle  = desktops
dock_right   = status, buttons, extensions, tray, language, date, clock
```

**Pinned apps** come first and always have the same number: the first one is `1`, also after a restart. An app that isn't open is
faint. **To sort** them or the windows, drag them with the mouse or use the keys above. The number goes with the place. The order of
pinned apps is kept in the settings; that of windows lasts until wJump quits.

**The menu** of a window or app opens with a right-click, too. Each line has its key: `N` new window, `A` start as administrator,
`F` its folder, `M` minimize, `X` maximize, `P` pin or unpin, `C` close, `W` close all its windows, and a number to send it to that desktop.

**Icons next to the clock:** the dots, or `u` after the leader key, put a letter on all of them, also on those Windows hides. With
`Shift` the menu of the icon opens, and its entries get letters. The ones you pick in the settings are always on the dock. Windows
names the icons but not their apps, so one whose app can't be found shows its name.

**An app that wants you,** for example because of a new message, turns amber on the dock, and so does the dot of its desktop if it
is on another one. `Shift+W` after the leader key goes to it, to the last one first. Whether an app asks for you is up to the app: it is the same
sign that makes its button on the taskbar flash.

**The status** is one place for what matters right now, and takes none otherwise. It needs `status` in one of the parts of the dock. `Shift+I`
after the leader key or a click acts on it. If there are several, only the first of these shows:

| It says | When | `Shift+I` |
|---|---|---|
| `REC` | your keys and clicks are recorded | stops it |
| `time is up` | the timer is done | takes that away |
| `off here` | wJump is off in this app | |
| `code` | a notification with a login code came, up to three minutes ago. The code itself is not shown | copies it |
| `CAPS` | CapsLock is on | turns it off |
| `9 min` | a timer runs | stops it |
| `mic` | an app uses the microphone | goes to that app |
| `playing`, `paused` | music or a video plays, or you paused it like this | pauses it, goes on |

**Network, volume and battery** are signs as on the taskbar: add `network`, `volume` and `battery`. A click opens the
[control panel](#control-panel), a right-click the quick settings of Windows, and the mouse wheel over the volume changes it. The network is amber while there is no internet, the battery from 20% down.
A PC without a battery shows none.

**Buttons** run commands, your sequences and saved window layouts, and show the keys that do the same after the leader key.
Both can be chosen from lists in the settings.

**To see the hidden taskbar for a while,** press `Shift+T` after the leader key. It stays until you press that again.

**Without the taskbar:** *Hide the taskbar* in the same place hides that of Windows completely, with or without the dock. It is back
when wJump quits, also after a crash. Meanwhile the Win key still opens the Start menu, the leader key and `u` the icons next to
the clock, and "wJump settings" is in the list of apps.

### Control panel

`Shift+J` after the leader key, or a click on network, volume or battery on the dock, or *Control panel* in the menu of the wJump icon,
shows what usually needs the mouse: the volume, also of each app that uses the speakers, the
microphone, brightness, dark mode, Wi-Fi, Bluetooth, the power mode, and quiet, which holds back notifications. Below is how full
the battery is. Each tile and slider has a letter.

| Key | Does |
|---|---|
| a letter, or `J` `K` | choose a tile or slider. The letter again flips a switch, or goes on to the next power mode |
| `H` `L` | less, more. With `Shift` in small steps |
| `1` to `9`, `0` | 10 to 90 percent, 100 percent |
| `M` | mute, also the microphone and single apps |
| `S`, `Y`, `Z` | screenshot, cast to another screen, accessibility: these open what Windows has |
| `C` | pick a color: go there with `H J K L`, and `P` copies it, as in `#3366CC` |
| `Enter` | flip a switch, mute |
| mouse | click a tile, drag a slider, or turn the wheel over it |

It shows only what this PC can do: other screens need DDC/CI, which some have turned off in their own menu. The letter of the sound
output goes on to the next one; with only one it opens the settings. Night light switches at once. Windows has no official way for these
two, so if an update changes how they work, their tiles open the settings of Windows instead. Quiet is "Do not disturb": what you allowed
in the settings of Windows still gets through. The power mode is kept apart for battery and cable, and needs Windows 11.

Opened with a click, it is next to what was clicked; with keys it is in the middle of the screen. So are the day and the list of the
heaviest apps.

### Today

`Shift+E` after the leader key, or a click on the clock of the dock, or *Today* in the menu of the wJump icon, shows the day: what plays, a timer, what is to do, what you copied last
(if the clipboard history is on), and the month.

| Key | Does |
|---|---|
| `H` `P` `L` | the track before, pause or play, the next track |
| `A` `S` | a timer of 5 or 15 minutes. `T` takes any time, as in `40 tea`, and `F` stops it |
| `D` | 25 minutes without notifications. Afterwards they are on again, unless they were off before |
| `N` | write down something to do. With a time, as in `lunch 13:00`, wJump reminds you |
| `1` to `9` | done, or not done after all |
| `Q` `W` `E`, `V` | paste one of the last three things you copied, or see all |
| `←` `→` | another month |
| `I`, `C` | the last notifications, the control panel |

What is to do is kept in a readable file next to the settings, `config.todo`. What is done is gone the next day, all else stays. Only things
written for today remind you. Appointments of other calendars are not shown: Windows gives them only to apps from its Store.

### Processor, memory and the heaviest apps

`Shift+M` after the leader key shows how busy processor and memory are, the disk, the network, the battery and the five apps
that need most. `1` to `5` choose one, `Enter` goes to it, and `X` closes it after asking. It closes like with the mouse, so the app can still
ask to save.

For processor and memory on the dock, add `load` to one of its parts. They turn amber from 85% of the processor or 90% of the memory. A click
opens the list. They are read every 2.5 seconds, and not while the dock hides or the screen is locked.

### Clipboard history

Turn it on in the settings under *Behavior*. Then the leader key and `V` list what you copied: texts, files and pictures, the
newest first. Type to search, and press

| Key | |
|---|---|
| `Enter` | paste it into the app you are in |
| `Shift+Enter` | only copy it |
| `Ctrl+Enter` | take it out of the list |

It is off until you turn it on. It keeps 200 things for 7 days (`clipboard_most`, `clipboard_days`), 20 of them pictures, and texts
up to 200 KB. They are in `config.clipboard` next to the settings, encrypted so that only your Windows account can read them. Never kept:

- what an app marks as private, as password managers do, and login codes that wJump copies
- what is copied in the apps you name in `clipboard_not_in`

*Forget everything copied* in the list of commands (`p`) deletes all of it, and so does turning it off.

**Snippets** are texts you need again and again, such as an address. Add them in the settings. They are in the same list, also while
the history is off, and in the list of apps by their name. They are saved with the settings and not encrypted, so don't keep passwords there.

### Timer

Type `timer 10` in the list of apps or the one on `p`: that is 10 minutes. `timer 90s`, `timer 1:30`, `timer 1h` and `timer 5 tea` work, too. When it
is done, there is a sound and a text. The time left is in the status on the dock. `timer` alone stops it. It ends when wJump does.

### The look

The settings and tutor windows take on your theme too.
The themes **Modern** and **Modern light** (settings, page Look) have one calm accent color, round lists and keys in small boxes. The dock
is one full bar in every theme: a short line under each open app, a longer one in the accent color under the active app and desktop, and
two rings for processor and memory (processor first). `dock_style = classic` brings back filled boxes, dots and text.

### Extensions

Small programs of your own for the launcher and the dock: any script or exe. An extension is a folder with a file
`extension.ini`. The folders are in `extensions`, next to the settings (Settings, **Extensions**, "Open the folder"). Four
examples can be added there: close a process, keep the PC awake, GitHub notifications, sessions of Claude Code.

```ini
name    = Close a process
command = powershell -NoProfile -ExecutionPolicy Bypass -File processes.ps1
# Optional: type "kill chrome" in the launcher
word    = kill
# nothing, list or text
shows   = list
# nothing, typed (what follows the word) or selected (the selected text)
input   = nothing
# Optional: prints the line for the dock, this often
bar     = bar.cmd
every   = 60s
```

What a program prints, with a Tab between the parts:

- **list:** `title`, `detail`, what `Enter` does, what `Shift+Enter` does. That is `open` with an address or file, `copy`
  with a text, or `run` with anything: this starts the program again and hands it over. Without it `Enter` copies the title.
- **text:** lines to read. `Enter` copies one, `Shift+Enter` all.
- **nothing:** the first line is shown for a moment. The program may go on.
- **bar:** a short text, and `green`, `yellow` or `red`. Nothing is shown if it prints nothing. A click starts `command`.
  The dock needs `extensions` in one of its parts.

The program gets text on its standard input, never as part of a command. The variable `WJUMP` says why it runs: `start`,
`run` or `bar`. It should write UTF-8.

An extension can do all that you can, so it starts only after you **allowed it in the settings**, and has to be allowed again when
a file in its folder changes. Files outside of its folder are not watched, and temporary files belong somewhere else.

A list ends its program when it closes. For the dock nothing runs while the dock is hidden or the PC is locked, and what fails three times
is paused until you click it. The settings show what the runs cost. To start one with a key after the leader key, or as a step of a
sequence, write `run "folder"`.

### With the mouse

Everything wJump shows can be clicked as well: hints, the rows of every list, the parts of the grid, and the keys in a line of
help, such as `Esc`. On a hint the right button right-clicks, and `Shift` and `Ctrl` mean the same as with a letter. In the window
list `Shift` and a click close a window. The wheel goes through a list, and a click next to it closes it.

To drag an item, press the button on its hint and let go where the item should be, or on another hint.

### Searching

Every search is fuzzy: type parts of words in any order (`as sav` finds "Save as") or leave letters out
(`ntpd` finds "Notepad"). Exact matches come first. If nothing matches well, one wrong, swapped or extra letter in a word
is forgiven, too (`notrpad`), from four letters on and if the first letter is right.

### Leader key

Press `Ctrl+Space`; a panel shows what can follow. All of these keys can be changed.

The five commands you use most come first, once you have used them three times. The number is in the settings, 0 turns it off.
How often each was used is kept in `config.usage`, next to the settings.

| Key | Effect |
|---|---|
| `f` `/` `s` | hints, search, scroll |
| `i` | go to the text field; hints if there are several |
| `.` | repeat the last action on the same item |
| `b` | switch windows, same as `Ctrl+'` |
| `p` | find an open window, a browser tab or a wJump action by name |
| `r` | click several items, one after another, until `Esc` |
| `y`, hint | copy the text of an item |
| `l`, hint | copy the address of a link |
| `n`, hint | click in a notification that is showing: open it, press its buttons or dismiss it. The hints are in a list next to it |
| `H`, hint | open the list of the last notifications (`Win+N`) with hints: open one, dismiss it, or clear all |
| `C` | copy the login code in a notification that is showing, or else in the last ones |
| `u`, hint | click an icon next to the clock, also a hidden one. With `Shift` its menu |
| `j`, then `j` `k` | quieter, louder; the list stays, and a held key goes on |
| `j`, then `h` `l` / `p` / `m` | previous, next track / play or pause / sound off or on |
| `v`, line, first word, last word | select text and copy it, see below |
| `Y` | copy the text in a part of the screen, also from pictures and videos, see below |
| `q` / `e`, the same way | select text and Google it / select text to replace it: type over it or paste |
| `a`, line, word | put the cursor before a word and type there. With `Shift` on the last letter behind it |
| `h`, hint | move the mouse there. What shows up then gets hints too |
| `c`, hint | middle-click |
| `D`, hint, window's letter | drag an item to another window. Then `Space` drops it in the middle, or zoom in first as in the grid |
| `m` | mouse mode: `H` `J` `K` `L` move, `Shift` far, `Ctrl` fine, `Space` click, `V` hold the button, `P` copy the color |
| `g` | click anywhere with a grid, see below |
| `o` | go back to the text field you were in before, or to the window. Again: the other way |
| `k`, hint, key | give an item a key of its own, see below |
| `J` | the control panel: volume, brightness, power mode, quiet, see below |
| `E` | today: music, timer, things to do, calendar, see below |
| `M` | what needs processor and memory, see below |
| `T` | show the hidden taskbar, or hide it again |
| `I` | act on the status on the dock, see there |
| `W` | go to the app that wants you, the one that is amber on the dock |
| `O`, hint | click something, also in another window, and come back to the text you were typing |
| `F`, then `Q W E` `A S D` `Z X C` or an arrow | short hints only in that ninth or half of the window |
| `Q` | record a sequence of your own, and stop recording, see below |
| `R`, hint | note that this hint is wrong. `Space` instead: a hint is missing, choose where. See below |
| `t` | fix selected text that was typed in the wrong keyboard layout |
| `w`, then `h` `j` `k` `l` | go to the window on that side |
| `w`, then `H` `L` `K` `J` | left half, right half, maximize or restore, minimize |
| `w`, then `y` `u` `b` `n` | quarters: top left, top right, bottom left, bottom right |
| `w`, then `a` `s` `d` | left, middle, right third |
| `w`, then `v`, window's letter | this window on the left half, that one on the right |
| `w`, then `z` | the layouts of Windows (`Win+Z`): press the number on one, then that of a place |
| `w`, then `t` | keep the window on top of all others, or no longer |
| `w`, then `c` | center |
| `w`, then `o` / `O` | move to the other screen / and maximize it there |
| `w`, then `i` | swap this window with the top one on the other screen. Each takes the other's place and size |
| `w`, then `e` | go to the other screen, to its top window |
| `w`, then `r` | move the window in steps with `H` `J` `K` `L`, with `Shift` make it narrower, taller, shorter or wider, with `Ctrl` in small steps, until `Esc` |
| `w`, then `x` / `m` + letter | close the window / mark it |
| `w`, then `S` + letter | save where all windows are, see below |
| `w`, then `w` + letter | put all windows back as saved |
| `d`, then `h` `l` or `1`-`9` | go to another virtual desktop |
| `d`, then `H` `L` or `Shift` + number | take the window along to that desktop |
| `d`, then `s` + number | send the window to that desktop and stay here |
| `d`, then `n` / `x` | new desktop / close this one, keeping its windows |
| `'` + letter | go to a marked window |

`d`, `s` and a number sends the active window to another desktop while you stay. For a window that isn't active, open its menu on the dock (leader key, then `Shift` + its number) and press
the number of the desktop. In the window switcher, press that number and then the window's letter.

`p` also finds windows on other desktops. Taking a window along needs Windows 11 24H2 or later.

### Selecting text

`Ctrl+Space`, then `v`. There are three ways, to choose in the settings under *Behavior*:

| `select_by` | How it goes |
|---|---|
| `line` | Each line gets a hint beside it. Type one, and its words get hints. Then type the first word and the last. For a last word in another line, type the hint of that line first |
| `letters` | Nothing is covered. Type the first two letters of a word (`Space` ends a word of one letter). If several words start like that, they get hints |
| `word` | Every word gets a hint at once |

`Enter` takes the whole line, or what is left of it after the first word. `Shift+Enter` does the same with the
paragraph. `Backspace` goes back one step.

The words are chosen the same way to Google the text (`q`), replace it (`e`) or put the cursor there (`a`).
For the cursor one word is enough, and `Enter` puts it at the end of the line.

### A key of its own

For a button you use every day: `Ctrl+Space`, `k`, type its hint, then press a number from `1` to `9` or a letter. From
then on that key alone is its hint in this app. A number leaves all other hints as they are; with a letter some of
them change once. `Backspace` instead of a key takes it away. If typing over hints searches by name, press a
number as it is, and a letter with `Shift` as usual.

The item is recognised by its name and type. So items without a name can't have a key, and neither can those
where another one shown has the same name. Items on the taskbar or in other windows can't have one either.

### Hints that are missing or wrong

`Ctrl+Space`, `R`, and the hint that is wrong. If one is missing, press `Space` and zoom in on the place with the grid,
then `Space` again. This adds a line to `config.reports`, next to the settings: the app, the place, and what kind of item Windows
sees there. No names, titles or texts, and nothing is sent anywhere. With that, it can be fixed.

### Window layouts

Arrange your windows, then press `Ctrl+Space`, `w`, `S` and a letter. `Ctrl+Space`, `w`, `w` and that letter
puts them back, also after a restart. Windows that were opened since stay where they are. A program that is not
running is not started. Of several windows of one app, the one with the same title is taken first.

They are in `config.windows` next to the settings, with the names of the apps but not the titles of the windows.

### Grid

For places that can't get a hint, such as pictures, maps and games: `Ctrl+Space`, then `g`. The window is
split into nine parts, and `Q W E` / `A S D` / `Z X C` zoom into one of them. `Space` clicks the middle
(with `Shift` right-click, with `Ctrl` double-click), `Backspace` zooms out, `M` goes on in mouse mode.

### Text from a part of the screen

`Ctrl+Space`, then `Y`. Zoom in as with the grid, and `Enter` copies the text of that part. For a part that
does not fit the grid, press `Space` where it starts, zoom in where it ends, and press `Space` again: everything
from one to the other is copied. An outline shows it. The text is read on your computer.

### Wrong keyboard layout

Typed `ghbdsn` instead of `привіт`? Select it and press `Ctrl+Space`, then `t`. The text is typed again as
in your next layout, and that layout is turned on. Press it again within five seconds for the one after
that, in the end the original. It works for text on one line, with the layouts you have in Windows.

### Your own sequences

One key after the leader key can do several things. Add them in the settings under *Leader keys*; in the
settings file they look like this:

```
sequence = N | New note | ctrl+n wait 300 type "Hello" enter
sequence = x | Export | click "File > Export" click "OK"
```

The easy way is to record one: press `Ctrl+Space`, `Q`, do the steps as usual, and press the same keys again. The settings
open with the steps written down. Choose a key and a name, and save. While it records, the icon next to the clock is a red dot;
after five minutes or 100 steps it stops by itself. Keys, typed text and clicks are recorded, with hints or the mouse.
Dragging and most other wJump commands are left out, and so are clicks on things without a name; the settings say so.
Text in password fields is not recorded, but a terminal doesn't say that it is asking for a password. So don't type one there.

A step is a key or combination, `type "text"`, `click "name"` (an item in the window or an entry of a
classic menu; it waits up to 3 seconds for it), the same with `double-click` and `right-click`, or `wait` with milliseconds. If an item is missing or two
have the same name, the sequence stops. An app can have its own under `[app]`. Don't put passwords there:
the file is plain text.

### Scrolling

Press `Ctrl+Shift+;` to scroll: `J` `K` lines, `D` `U` pages, `H` `L` sideways, `G` top,
`Shift+G` end, `Esc` to stop. If a window has several areas, they are numbered: press the number to go on
in that one, or `Tab` and `Shift+Tab` for the next and the one before.

## Settings

Click the wJump icon next to the clock, or start wJump a second time. You can change the hotkeys,
hint letters, your own sequences, the look of the hints and the search bar (13 themes, colors, fonts, position, corners,
borders, shadows, spacing, opacity, app icons in the lists), the dock and where to look, and export or import everything as a file.

The window works without a mouse: press the letter shown next to a page to open it, `/` to find a
setting and `Ctrl+S` to save.

wJump can be turned off in chosen apps, and an app can have its own settings:

```
off_in = game, mstsc

[chrome]
font_size = 16
```

Settings are kept in `%APPDATA%\wJump\config.ini`, plain `name = value` lines. Wrong values are
reported and replaced by defaults. The window needs Microsoft Edge WebView2, which is part of
Windows 11.

## Build

```
cargo build --release
target\release\wjump.exe            run in the background
target\release\wjump.exe --settings open the settings
target\release\wjump.exe --tutor    practise the keys
target\release\wjump.exe --quit     stop it
target\release\wjump.exe --help     all options
```

GitHub Actions runs the tests and builds the exe on every push to `main`. To publish a release, set
the version in `Cargo.toml`, commit, then push a tag with the same version:

```
git tag v0.1.0
git push origin v0.1.0
```

Tests: `cargo test`, `node tests/settings.mjs`, `node tests/tutor.mjs`, then `pwsh tests/e2e.ps1` (takes over keyboard and
mouse for about five minutes). `-Only mouse,words` runs only these parts, `-Parts` lists all of them.

Apps running as administrator can only be clicked if wJump runs as administrator too. The window list marks
them with "Admin".

See [PLAN.md](PLAN.md) for what is left. Notes for contributors are in [CLAUDE.md](CLAUDE.md).

## License

[MIT](LICENSE)
