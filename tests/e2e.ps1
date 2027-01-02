# End-to-end test: real hotkey, real keystrokes, real clicks, in a throwaway window.
# Keep hands off the keyboard and mouse while it runs: a few minutes for all of it, seconds for a part.
#   pwsh tests/e2e.ps1 -Only mouse,words    only these parts
#   pwsh tests/e2e.ps1 -Parts               their names
#   pwsh tests/e2e.ps1 -Only mouse -Other   with the test window on another screen; not for windows, together, desktops
#   -Sharp                                  test windows that draw for each screen's scaling, as new apps do. Windows enlarges the
#                                           others, and then sizes them wrongly at the edge between two screens and loses some turns
#                                           of the wheel, also without wJump. So "areas" needs this with -Other
# A part is what is between "#region" and "#endregion". It must not need anything from another one.
[CmdletBinding()] # or a wrong parameter would be ignored
param([string]$Exe = "$PSScriptRoot\..\target\release\wjump.exe", [string[]]$Only, [switch]$Parts, [switch]$Other, [switch]$Sharp)
$ErrorActionPreference = 'Stop'
if ($PSScriptRoot) { $here = $PSScriptRoot } # empty in the chosen parts below
if ($Only -or $Parts) {
    $lines = Get-Content -LiteralPath $PSCommandPath
    $names = @($lines -match '^\s*#region ' -replace '^\s*#region ')
    if ($Parts) { return $names }
    $Only = $Only -split '[, ]+' # with -File, a list comes as one text
    $unknown = $Only | Where-Object { $_ -notin $names }
    if ($unknown) { throw "no part is called $($unknown -join ', '). There are: $($names -join ', ')" }
    $part = $null
    # The others become empty lines, so the numbers of lines in errors stay right.
    $text = foreach ($line in $lines) {
        if ($line -match '^\s*#region (.+)') { $part = $Matches[1] }
        if ($part -and $part -notin $Only) { '' } else { $line }
        if ($line -match '^\s*#endregion') { $part = $null }
    }
    . ([scriptblock]::Create($text -join "`n")) -Exe $Exe -Other:$Other -Sharp:$Sharp
    return
}
Add-Type -Namespace W -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, System.UIntPtr extra);
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern System.IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[DllImport("user32.dll")] public static extern bool ShowWindowAsync(System.IntPtr h, int n);
[DllImport("user32.dll")] public static extern System.IntPtr GetAncestor(System.IntPtr h, uint f);
[StructLayout(LayoutKind.Sequential)] public struct Spot { public int X, Y; }
[DllImport("user32.dll", EntryPoint = "WindowFromPoint")] static extern System.IntPtr AtSpot(Spot p);
public static System.IntPtr WindowFromPoint(int x, int y) { return AtSpot(new Spot { X = x, Y = y }); }
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern System.IntPtr FindWindowEx(System.IntPtr parent, System.IntPtr after, string cls, string title);
[DllImport("user32.dll")] public static extern bool PostMessage(System.IntPtr h, uint msg, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")] public static extern bool IsZoomed(System.IntPtr h);
[DllImport("user32.dll")] public static extern bool IsIconic(System.IntPtr h);
[DllImport("user32.dll")] public static extern bool IsWindow(System.IntPtr h);
[DllImport("user32.dll")] public static extern bool GetWindowRect(System.IntPtr h, int[] r);
[DllImport("user32.dll")] public static extern short GetAsyncKeyState(int vk);
[DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")] public static extern long GetStyle(System.IntPtr h, int what);
[DllImport("dwmapi.dll")] public static extern int DwmGetWindowAttribute(System.IntPtr h, int what, out int value, int size);
[DllImport("dwmapi.dll", EntryPoint = "DwmGetWindowAttribute")] public static extern int GetFrame(System.IntPtr h, int what, int[] r, int size);
[DllImport("user32.dll")] public static extern System.IntPtr SetThreadDpiAwarenessContext(System.IntPtr c);
[DllImport("user32.dll")] public static extern bool SetWindowPos(System.IntPtr h, System.IntPtr after, int x, int y, int w, int t, uint flags);
[DllImport("user32.dll")] public static extern System.IntPtr MonitorFromWindow(System.IntPtr h, uint flags);
[DllImport("shcore.dll")] public static extern int GetDpiForMonitor(System.IntPtr m, int kind, out uint x, out uint y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, uint x, uint y, int data, System.UIntPtr extra);
[DllImport("user32.dll")] public static extern bool FlashWindowEx(int[] info);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out System.Drawing.Point p);
'@ -ReferencedAssemblies System.Drawing.Primitives
[void][W.U]::SetThreadDpiAwarenessContext(-4) # or places would be in other units than those of wJump
$env:WJUMP_SHARP = if ($Sharp) { '1' } # for the test windows
$dir = Join-Path ([IO.Path]::GetTempPath()) "wjump-e2e-$PID"
[void](New-Item -ItemType Directory $dir)
$events = "$dir\events.txt"; $log = "$dir\wjump.log"; $config = "$dir\config.ini"
# Only the test window, so labels match what --dump prints.
Set-Content $config "taskbar = false`nother_windows = false`nocr_when_empty = false"
$CAPS = 0x14; $CTRL = 0x11; $SHIFT = 0x10; $ESC = 0x1B; $TAB = 9; $SEMI = 0xBA; $SLASH = 0xBF; $SPACE = 0x20; $ALT = 0x12; $ENTER = 13; $DOWN = 0x28
$script:failed = 0

function Lines($path) { if (Test-Path $path) { @(Get-Content -LiteralPath $path) } else { @() } }
function WaitFor([scriptblock]$cond, $ms = 3000) {
    $sw = [Diagnostics.Stopwatch]::StartNew()
    while ($sw.ElapsedMilliseconds -lt $ms) { if (& $cond) { return $true }; Start-Sleep -Milliseconds 15 }
    $false
}
function Down($vk) { [W.U]::keybd_event($vk, 0, 0, [UIntPtr]::Zero) }
function Up($vk) { [W.U]::keybd_event($vk, 0, 2, [UIntPtr]::Zero) }
function Tap($vk) { Down $vk; Up $vk }
function Guard { if ([W.U]::GetForegroundWindow() -ne $hwnd) { throw 'Test window lost focus; stopped before sending keys elsewhere.' } }
function ShownCount { @(Lines $log | Where-Object { $_ -like 'shown*' }).Count }
function WaitShown($n) { if (-not (WaitFor { (ShownCount) -gt $n } 6000)) { throw "hints did not appear: $(Lines $log)" } }
function Hints([switch]$Scroll) {
    Guard
    $n = ShownCount
    Down $CTRL; if ($Scroll) { Down $SHIFT }
    Tap $SEMI
    if ($Scroll) { Up $SHIFT }; Up $CTRL
    WaitShown $n
}
function TypeText($text) { foreach ($c in $text.ToUpper().ToCharArray()) { Tap ([byte]$c) } }
function Reload($text) {
    $n = @(Lines $log | Where-Object { $_ -eq 'settings loaded' }).Count
    Set-Content $config $text
    [void][W.U]::PostMessage([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), 0x801E, 0, 0)
    [void](WaitFor { @(Lines $log | Where-Object { $_ -eq 'settings loaded' }).Count -gt $n })
}
function LabelOf($name) {
    Start-Sleep -Milliseconds 350 # wJump writes the letters it gave to a file a moment after closing
    # Retries because a window or menu needs a moment to expose its elements after opening.
    $sw = [Diagnostics.Stopwatch]::StartNew()
    do {
        # Piped, because PowerShell does not wait for a windowed exe otherwise.
        $all = @(& $Exe --config $config --dump $hwnd 2>$null | ForEach-Object { $_ })
        $row = $all | ForEach-Object { , ($_ -split "`t") } | Where-Object { $_[1] -eq $name } | Select-Object -First 1
        if ($row) { return $row[0] }
        Start-Sleep -Milliseconds 50
    } while ($sw.ElapsedMilliseconds -lt 2000)
    throw "element '$name' was not found in:`n$($all -join "`n")"
}
function TypeLabel($label, $mod) {
    for ($i = 0; $i -lt $label.Length; $i++) {
        $last = $mod -and $i -eq $label.Length - 1
        if ($last) { Down $mod }
        Tap ([byte][char]$label[$i])
        if ($last) { Start-Sleep -Milliseconds 40; Up $mod }
    }
}
function Check($what, [bool]$ok) {
    if ($ok) { "PASS  $what" } else { $script:failed++; "FAIL  $what" }
}
function Saw($event) { WaitFor { (Lines $events) -contains $event } 1500 }

function OpenTarget([string[]]$extra) {
    $script:target = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList (@('-NoProfile', '-File', "`"$here\target.ps1`"", '-Out', "`"$events`"") + $extra)
    if (-not (WaitFor { (Lines $events) -like 'hwnd:*' } 15000)) { throw 'test window did not open' }
    $script:hwnd = [IntPtr][long](@(Lines $events) -like 'hwnd:*')[0].Substring(5)
    if ($Other) {
        $to = [Windows.Forms.Screen]::AllScreens | Where-Object { -not $_.Primary } | Select-Object -First 1
        if (-not $to) { throw 'There is only one screen' }
        # Twice, as its size can change when it gets there.
        foreach ($i in 1, 2) {
            $r = [int[]]::new(4); [void][W.U]::GetWindowRect($hwnd, $r); $a = $to.WorkingArea
            [void][W.U]::SetWindowPos($hwnd, 0, $a.X + ($a.Width - $r[2] + $r[0]) / 2, $a.Y + ($a.Height - $r[3] + $r[1]) / 2, 0, 0, 0x15)
            Start-Sleep -Milliseconds 200
        }
    }
    $x = $y = [uint32]0; [void][W.U]::GetDpiForMonitor([W.U]::MonitorFromWindow($hwnd, 2), 0, [ref]$x, [ref]$y); $script:dpi = $x
}
function FocusTarget {
    # Windows gives focus only to the program behind the latest input; 0xE8 is a key no app uses.
    # Asked again if refused: a window that is just closing can still hold on to the focus.
    foreach ($try in 1..5) {
        Tap 0xE8
        [void][W.U]::SetForegroundWindow($hwnd)
        if (WaitFor { [W.U]::GetForegroundWindow() -eq $hwnd } 600) { return }
    }
}
function OverlayVisible { [W.U]::IsWindowVisible([W.U]::FindWindow('wJumpOverlay', [NullString]::Value)) }

# Types a command after the leader key. Capitals are typed with Shift.
function Leader($keys) {
    Guard
    Down $CTRL; Tap $SPACE; Up $CTRL; Start-Sleep -Milliseconds 80
    foreach ($c in $keys.ToCharArray()) {
        $vk = switch ($c) { "'" { 0xDE } '/' { $SLASH } '.' { 0xBE } default { [int][char]::ToUpper($c) } }
        if ([char]::IsUpper($c)) { Down $SHIFT; Tap $vk; Start-Sleep -Milliseconds 40; Up $SHIFT } else { Tap $vk }
    }
}
# A key while CapsLock is held.
function Caps($c, $mod) {
    Guard
    if ($mod) { Down $mod }
    Down $CAPS; Tap ([byte][char]$c); Up $CAPS
    if ($mod) { Start-Sleep -Milliseconds 40; Up $mod }
    Start-Sleep -Milliseconds 40
}
function LastText { "$(@((Lines $events) -like 'text:*')[-1])" }
function LeaderPalette($name) { LeaderHints 'p'; TypeText $name; Tap $ENTER }
function LeaderHints($keys) { $n = ShownCount; Leader $keys; WaitShown $n }
function Volume { $l = @(& $Exe --controls | Where-Object { $_ -like '*Volume*Level*' })[0]; if ($l -match 'at: (\d+), muted: false') { [int]$Matches[1] } }
function Active { [W.U]::GetForegroundWindow() }
function Left($h) { $r = [int[]]::new(4); [void][W.U]::GetWindowRect($h, $r); $r[0] }
function OnTop($h) { ([W.U]::GetStyle($h, -20) -band 8) -ne 0 }
function Cloaked($h) { $v = 0; [void][W.U]::DwmGetWindowAttribute($h, 14, [ref]$v, 4); $v -ne 0 }
function Place($h) { $r = [int[]]::new(4); [void][W.U]::GetWindowRect($h, $r); "$r" }
function Count($event) { @(@(Lines $events) -eq $event).Count } # @, as a single line would be compared as such

Add-Type -AssemblyName System.Windows.Forms
$locked = Get-Process LogonUI -ErrorAction Ignore | Where-Object SessionId -eq (Get-Process -Id $PID).SessionId
if ($locked -or [W.U]::GetForegroundWindow() -eq 0) { throw 'The screen is locked, or no window is active' }
if ([W.U]::FindWindow('wJumpOverlay', [NullString]::Value) -ne 0) { throw 'wJump is running. Close it first: wjump.exe --quit' }
# Another program can have it open for a moment.
$clipboard = foreach ($try in 1..20) { try { [Windows.Forms.Clipboard]::GetDataObject(); break } catch { if ($try -eq 20) { throw }; Start-Sleep -Milliseconds 100 } }
# Only text can be put back reliably; with anything else on it the copy checks are left out.
$canCopy = -not $clipboard -or -not $clipboard.GetFormats() -or [Windows.Forms.Clipboard]::ContainsText()
$clipText = if ($canCopy) { Get-Clipboard -Raw }
$second = $third = $null; $tutor = [IntPtr]::Zero; $capsLock = [Console]::CapsLock
$old = [Drawing.Point]::Empty; [void][W.U]::GetCursorPos([ref]$old)
$target = $app = $null
try {
    # Windows open on the screen where the mouse is, and the parts expect the main one.
    $main = [Windows.Forms.Screen]::PrimaryScreen.Bounds; [void][W.U]::SetCursorPos($main.X + $main.Width / 2, $main.Y + $main.Height / 2)
    OpenTarget
    $app = Start-Process $Exe -PassThru -ArgumentList '--config', "`"$config`"", '--log', "`"$log`""
    if (-not (WaitFor { (Lines $log) -contains 'ready' })) { throw 'wJump did not start (already running?)' }
    FocusTarget

    $first = $hwnd
    $wheel = { [W.U]::mouse_event(0x800, 0, 0, -120, [UIntPtr]::Zero) }
    $scrolled = { @((Lines $log) -eq 'scrolled').Count }
    function NewTarget($kind) { $target.Kill(); [void]$target.WaitForExit(2000); Remove-Item -LiteralPath $events; OpenTarget $kind; FocusTarget; Guard }
    $more = "$dir\more.txt"
    # Another window with the letter X.
    function OpenThird {
        Remove-Item -LiteralPath $more -ErrorAction Ignore
        $script:third = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-File', "`"$here\target.ps1`"", '-Out', "`"$more`"", '-Title', '"Wombat window"', '-First', 'Zebrawombat'
        if (-not (WaitFor { (Lines $more) -like 'hwnd:*' } 15000)) { throw 'third window did not open' }
        $script:wombat = [IntPtr][long](@(Lines $more) -like 'hwnd:*')[0].Substring(5)
        $script:hwnd = $wombat; FocusTarget; Leader 'wmX'; Start-Sleep -Milliseconds 100
        $script:hwnd = $first; FocusTarget; Leader "'x"
        # Surely ours, or a window of the user would be closed.
        if (-not (WaitFor { (Active) -eq $wombat } 1500)) { throw 'the letter is not of our window' }
        $script:hwnd = $first; FocusTarget
    }
    $vd = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\VirtualDesktops'
    $ids = [byte[]](Get-ItemProperty $vd -ErrorAction SilentlyContinue).VirtualDesktopIDs
    function Current { [guid]::new([byte[]](Get-ItemPropertyValue $vd CurrentVirtualDesktop)).ToString() }
    # The number of a desktop where we are not.
    $there = if ($ids.Count -ge 32) { if ((Current) -eq [guid]::new([byte[]]$ids[0..15]).ToString()) { '2' } else { '1' } }

    #region clicks
    $l = LabelOf 'Alpha'; Hints; TypeLabel $l
    Check 'hint clicks a button' (Saw 'click:Alpha')
    $l = LabelOf 'One'; Hints; TypeLabel $l $CTRL
    Check 'Ctrl + last letter double-clicks' (Saw 'double:One')
    $l = LabelOf 'Two'; Hints; TypeLabel $l $SHIFT
    Check 'Shift + last letter right-clicks' (Saw 'right:Two')
    $l = LabelOf 'Three'; Hints; Tap $TAB; TypeLabel $l
    Check 'Tab switches to double-click' (Saw 'double:Three')

    # The hints that come by themselves are only on the new items, so the labels are S, A, ...
    $l = LabelOf 'FileMenu'; $n = ShownCount; Hints; TypeLabel $l
    Check 'hint opens a menu' (Saw 'menu:opened')
    WaitShown ($n + 1)
    Check 'the opened menu gets hints by itself, and only the menu' ((@(Lines $log) -like 'shown*')[-1] -like 'shown Opened elements=1 *')
    Tap ([byte][char]'S')
    Check 'hint clicks inside the opened menu' (Saw 'menu:OpenItem')
    $l = LabelOf 'Alpha'; $n = ShownCount; Hints; TypeLabel $l $SHIFT; WaitShown ($n + 1)
    Tap ([byte][char]'A')
    Check 'a right-click menu gets hints too' (Saw 'context:Second')
    $n = ShownCount; Hints; TypeLabel $l $SHIFT; WaitShown ($n + 1)
    Tap $DOWN; Start-Sleep -Milliseconds 60; Tap $ENTER
    Check 'arrows go on in the opened menu' (Saw 'context:First')
    # Held: the app gets the repeats and the release.
    $n = Count 'context:Second'; $shown = ShownCount; Hints; TypeLabel $l $SHIFT; WaitShown ($shown + 1)
    Down $DOWN; Start-Sleep -Milliseconds 100; Down $DOWN; Up $DOWN; Start-Sleep -Milliseconds 60; Tap $ENTER
    Check 'also an arrow that is held' (WaitFor { (Count 'context:Second') -eq $n + 1 } 1500)

    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`nmenu_hints = false"
    $l = LabelOf 'FileMenu'; $n = ShownCount; Hints; TypeLabel $l
    Start-Sleep -Milliseconds 1200
    Check 'no hints by themselves when that is turned off' ((ShownCount) -eq $n + 1)
    $l = LabelOf 'OpenItem'; Hints; TypeLabel $l
    Check 'the hotkey puts hints on an open menu' (WaitFor { @((Lines $events) -eq 'menu:OpenItem').Count -eq 2 } 1500)
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"

    $l = LabelOf 'Editor'; Hints; TypeLabel $l; Start-Sleep -Milliseconds 100
    $clicks = @(Lines $events).Count
    Hints; Tap ([byte][char]'Z'); Tap $ESC; Start-Sleep -Milliseconds 150
    Check 'Esc cancels and no key leaks into the app' (@(Lines $events).Count -eq $clicks)
    Guard; Tap ([byte][char]'X')
    Check 'typing works normally afterwards' (WaitFor { @(Lines $events) -like 'text:?' } 1500)

    Hints; Tap $SLASH; TypeText 'alph'; Tap $ENTER
    Check 'search by name clicks the match' (WaitFor { @((Lines $events) -eq 'click:Alpha').Count -eq 2 } 1500)
    Hints; Tap $SLASH; TypeText 'hidden'; Tap $ENTER
    Check 'search runs an entry of a closed menu' (Saw 'command:4242')
    $n = & $scrolled; Hints; Tap $SLASH; TypeText 'alph'; Start-Sleep -Milliseconds 60; & $wheel
    Check 'the wheel closes a search too' ((WaitFor { (& $scrolled) -gt $n } 1500) -and -not (OverlayVisible))
    Leader '.'
    Check 'leader, . repeats a menu command' (WaitFor { (Count 'command:4242') -eq 2 } 2000)
    #endregion
    #region mouse
    # Everything of wJump with the mouse. Without shadows its window ends where the list does.
    $plain = "taskbar = false`nother_windows = false`nocr_when_empty = false`nbar_shadow = false`nhint_shadow = false"
    function MouseTo($x, $y) { foreach ($off in 9, 5, 0) { [void][W.U]::SetCursorPos($x - $off, $y); [W.U]::mouse_event(1, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 15 } }
    function ClickAt($x, $y) { MouseTo $x $y; Start-Sleep -Milliseconds 40; [W.U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 20; [W.U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero) }
    function Box($h) { $r = [int[]]::new(4); [void][W.U]::GetWindowRect($h, $r); , $r }
    function OurBox { Box ([W.U]::FindWindow('wJumpOverlay', [NullString]::Value)) }
    function Closed { WaitFor { -not (OverlayVisible) } 1000 }
    Reload $plain
    $t = Box $hwnd; $l = LabelOf 'FileMenu'; $n = ShownCount; MouseTo ($t[0] + 200) ($t[3] - 60); Hints; TypeLabel $l; WaitShown ($n + 1)
    $menus = Count 'menu:OpenItem'; $b = OurBox; ClickAt (($b[0] + $b[2]) / 2) (($b[1] + $b[3]) / 2)
    Check 'a hint can be clicked with the mouse, and the menu below stays open for it' (WaitFor { (Count 'menu:OpenItem') -eq $menus + 1 } 1500)
    Leader 'm'; [void](WaitFor { OverlayVisible } 1500); Start-Sleep -Milliseconds 100; $b = OurBox
    $edge = 4 * $dpi / 96; $row = $b[3] - $b[1] - 2 * $edge # one line of help
    ClickAt ($b[2] - 30 * $dpi / 96) ($b[1] + $edge + $row / 2)
    Check 'a click on "Esc" in the help ends it' (Closed)
    $n = ShownCount; Leader 's'; WaitShown $n; Start-Sleep -Milliseconds 100; $b = OurBox # with the outline of the list
    $y = if ($b[1] -lt $t[1] + 100 * $dpi / 96) { $b[1] + $edge + $row / 2 } else { $b[3] - $edge - $row / 2 }
    MouseTo (($b[0] + $b[2]) / 2) $y; $n = @((Lines $events) -like 'wheel:-1').Count
    [W.U]::mouse_event(0x800, 0, 0, -120, [UIntPtr]::Zero)
    Check 'the wheel over the help scrolls the list' (WaitFor { @((Lines $events) -like 'wheel:-1').Count -gt $n } 1500)
    # The place of "G  top", from how wide the text before it is.
    $font = [Drawing.Font]::new('Segoe UI', 40); $wide = { param($s) [Windows.Forms.TextRenderer]::MeasureText($s, $font).Width }
    $help = 'Scroll:  J K  lines    D U  pages    G  top    Shift+G  end    Esc'; $part = (& $wide 'Scroll:  J K  lines    D U  pages    G  t') / (& $wide $help)
    $n = @((Lines $events) -like 'wheel:1').Count; $x = $b[0] + (12 + ($b[2] - $b[0]) * 96 / $dpi * $part - 32 * $part) * $dpi / 96
    ClickAt $x $y; $up = WaitFor { @((Lines $events) -like 'wheel:1').Count -gt $n } 1500; $now = [Drawing.Point]::Empty
    # Sending that many turns takes a while.
    $back = WaitFor { [void][W.U]::GetCursorPos([ref]$now); [Math]::Abs($now.X - $x) -lt 3 } 5000
    Check 'a click on "G  top" goes to the top, and the mouse comes back' ($up -and $back)
    Tap $ESC; [void](Closed)
    $n = ShownCount; Leader ''; Start-Sleep -Milliseconds 100; $b = OurBox; ClickAt ($b[0] + 60) ($b[1] + $edge + $row / 2)
    Check 'a row after the leader key can be clicked' (WaitFor { (ShownCount) -gt $n } 2000)
    Tap $ESC; [void](Closed)
    Leader ''; Start-Sleep -Milliseconds 100; $b = OurBox; ClickAt ($b[2] - 60) ($b[3] - $edge - $row / 2); # 32 rows, so the columns are equally long
    Start-Sleep -Milliseconds 250
    $sheet = (OurBox)[2] - (OurBox)[0] -gt $b[2] - $b[0]; $b = OurBox; ClickAt (($b[0] + $b[2]) / 2) (($b[1] + $b[3]) / 2); Start-Sleep -Milliseconds 150; $back = OverlayVisible; Tap $ESC
    Check 'the last row opens the help, and a click closes that' ($sheet -and $back -and (Closed))
    Leader 'w'; Start-Sleep -Milliseconds 100; ClickAt ($t[2] - 30) ($t[3] - 30)
    Check 'a click next to a list closes it' (Closed)
    Hints; Tap $SLASH; TypeText 'alph'; Start-Sleep -Milliseconds 150; $n = Count 'click:Alpha'; $b = OurBox
    ClickAt (($t[0] + $t[2]) / 2) ($b[3] - $edge - 1.5 * $row) # what is typed is below it
    Check 'a match of a search can be clicked' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    Leader 'g'; Start-Sleep -Milliseconds 100; $w = $t[2] - $t[0]; $h = $t[3] - $t[1]; ClickAt ($t[0] + $w / 6) ($t[1] + $h / 6); Start-Sleep -Milliseconds 100
    $n = Count 'click:Alpha'; $zoomed = (OurBox)[2] - (OurBox)[0]; Tap $ESC
    Check 'a part of the grid can be clicked' ((Closed) -and @(Lines $log)[-1] -eq 'clicked with the mouse')
    # Hints must not take the mouse from the app as long as it rests: what is there only under the mouse would go.
    $l = LabelOf 'Alpha'; $a = [int[]](($t[0] + 80 * $dpi / 96), ($t[1] + 125 * $dpi / 96)); MouseTo $a[0] $a[1]; Start-Sleep -Milliseconds 100; $n = Count 'hover:Alpha'
    Hints; Start-Sleep -Milliseconds 300; Tap $ESC; Start-Sleep -Milliseconds 200
    Check 'hints leave the resting mouse to the app' ((Count 'hover:Alpha') -eq $n)
    Hints; Down 0xDE; $hidden = Closed; Up 0xDE
    Check 'hints are hidden while a key is held' ($hidden -and (WaitFor { OverlayVisible } 1000))
    Tap $ESC; [void](Closed); Reload "$plain`nhint_place = center"
    $row = @(& $Exe --config $config --dump $hwnd | Where-Object { $_.Split("`t")[1] -eq 'Alpha' })[0]
    $a = [int[]]([regex]::Matches($row.Split("`t")[3], '-?\d+').Value); $a = [int[]]((($a[0] + $a[2]) / 2), (($a[1] + $a[3]) / 2))
    # Without a pause after the press: what counts is where the mouse was then.
    Hints; MouseTo $a[0] $a[1]; Start-Sleep -Milliseconds 100; $n = Count 'drag:Alpha'; [W.U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero)
    MouseTo $a[0] ($a[1] + 50 * $dpi / 96); MouseTo $a[0] ($a[1] + 90 * $dpi / 96); [W.U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero)
    Check 'a hint can be dragged, and its item goes there' (WaitFor { (Count 'drag:Alpha') -eq $n + 1 } 1500)
    Check 'and the window kept the focus all the time' ((Active) -eq $hwnd)
    #endregion
    #region typing
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`ntype_names = true"
    $l = LabelOf 'Alpha'; $n = Count 'click:Alpha'; Hints; TypeText 'alph'; Tap $ENTER
    Check 'a name can be typed right away' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    Hints; TypeLabel $l $SHIFT
    Check 'and Shift chooses a hint then' (WaitFor { (Count 'click:Alpha') -eq $n + 2 } 1500)
    $n = Count 'context:First'; $shown = ShownCount; Hints; TypeText 'alph'; Down $SHIFT; Tap $ENTER; Start-Sleep -Milliseconds 40; Up $SHIFT; WaitShown ($shown + 1)
    TypeText 'fir'; Tap $ENTER
    Check 'also in the menu that opens' (WaitFor { (Count 'context:First') -eq $n + 1 } 1500)
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"

    # AltGr is Ctrl with the right Alt. Many layouts have nothing on this key, but it must not cancel.
    function AltGr($vk) {
        Down 0xA2; [W.U]::keybd_event(0xA5, 0, 1, [UIntPtr]::Zero); if ($vk) { Tap $vk }; Start-Sleep -Milliseconds 60
        [W.U]::keybd_event(0xA5, 0, 3, [UIntPtr]::Zero); Up 0xA2
    }
    # Launchers such as Fluent Search can open on Ctrl+Alt, which rightly ends the search.
    AltGr; $taken = WaitFor { (Active) -ne $hwnd } 500; FocusTarget
    if ($taken) { 'SKIP  AltGr does not close the search (another program opens on Ctrl+Alt)' } else {
        $n = Count 'click:Alpha'; Hints; Tap $SLASH; TypeText 'alp'; AltGr 0x7B; Start-Sleep -Milliseconds 100
        $still = OverlayVisible; if ($still) { Tap $ENTER }
        Check 'AltGr does not close the search' ($still -and (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500))
    }

    Hints; [void][W.U]::PostMessage([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), 0x8015, 0, 0x205)
    $menu = WaitFor { [W.U]::IsWindowVisible([W.U]::FindWindow('#32768', [NullString]::Value)) } 1500
    Tap $ESC
    Check 'the tray menu gets the keys while hints are showing' ($menu -and (WaitFor { -not [W.U]::IsWindowVisible([W.U]::FindWindow('#32768', [NullString]::Value)) } 1500))
    if ($menu) { [void][W.U]::PostMessage([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), 0x1F, 0, 0) }
    FocusTarget

    Reload 'font_size = 900'
    $box = [IntPtr]::Zero
    [void](WaitFor { $script:box = [W.U]::FindWindow('#32770', 'wJump'); $script:box -ne 0 } 1500)
    $loads = @((Lines $log) -eq 'settings loaded').Count
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"
    Check 'settings are taken over while a warning is open' ($script:box -ne 0 -and @((Lines $log) -eq 'settings loaded').Count -eq $loads + 1)
    [void][W.U]::PostMessage($script:box, 0x10, 0, 0)
    Check 'the warning can be closed' (WaitFor { -not [W.U]::IsWindow($script:box) } 1500)
    FocusTarget
    #endregion
    #region scroll
    $from = LabelOf 'Alpha'; $to = LabelOf 'Three'
    Hints; 1..3 | ForEach-Object { Tap $TAB }; TypeLabel $from; Start-Sleep -Milliseconds 50; TypeLabel $to
    Check 'drag from one hint to another' (Saw 'drag:Alpha')

    Hints -Scroll; Tap ([byte][char]'J')
    Check 'scroll mode scrolls down' (Saw 'wheel:-1')
    Tap ([byte][char]'K')
    Check 'scroll mode scrolls up' (Saw 'wheel:1')
    Tap $ESC; Start-Sleep -Milliseconds 100

    $plain = [int][regex]::Match((@(Lines $log) -like 'shown Clickable*')[-1], 'elements=(\d+)').Groups[1].Value
    Reload 'taskbar = true'
    Hints; Tap $ESC
    $with = [int][regex]::Match((@(Lines $log) -like 'shown Clickable*')[-1], 'elements=(\d+)').Groups[1].Value
    Check "changed settings apply at once, taskbar gets hints ($plain -> $with)" ($with -gt $plain)
    #endregion
    #region leader
    Reload "taskbar = false`nocr_when_empty = false"
    $l = LabelOf 'Alpha'; $n = Count 'click:Alpha'
    LeaderHints 'f'; TypeLabel $l
    Check 'leader, f clicks with a hint' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    LeaderHints '.'
    Check 'leader, . repeats the last click' (WaitFor { (Count 'click:Alpha') -eq $n + 2 } 1500)
    1..3 | ForEach-Object { LeaderHints 's'; Tap $ESC; Start-Sleep -Milliseconds 60 }
    Check 'the commands that are used are counted' (WaitFor { (Lines "$dir\config.usage") -match '^key_scroll ([3-9]|\d\d)' } 1500)
    LeaderHints 'i'; Start-Sleep -Milliseconds 100; TypeText 'qq'
    Check 'leader, i goes to the text field' (WaitFor { @((Lines $events) -match '^text:.*\S\S').Count -gt 0 } 1500) # in any keyboard layout
    $n = (Count 'click:Alpha') - 1
    LeaderHints 'r'; $shown = ShownCount; TypeLabel $l; WaitShown $shown; TypeLabel $l; WaitShown ($shown + 1); Tap $ESC
    Check 'leader, r clicks one item after another' (WaitFor { (Count 'click:Alpha') -eq $n + 3 } 1500)
    $clicks = Count 'click:Alpha'; $shown = ShownCount; LeaderHints 'r'; & $wheel; WaitShown ($shown + 1); TypeLabel $l; TypeLabel $l
    Check 'after the wheel the hints come back, and letters typed ahead are kept' (WaitFor { (Count 'click:Alpha') -eq $clicks + 2 } 2500)
    Tap $ESC; Start-Sleep -Milliseconds 100; $n = (Count 'click:Alpha') - 3
    Hints; Down $SHIFT; Tap $SLASH; Start-Sleep -Milliseconds 40; Up $SHIFT; Start-Sleep -Milliseconds 200; $help = OverlayVisible; Tap $ESC; $still = OverlayVisible; TypeLabel $l
    Check '? shows help, and any key goes back to the hints' ($help -and $still -and (WaitFor { (Count 'click:Alpha') -eq $n + 4 } 1500))
    #endregion
    #region layer
    # M, N and X do nothing in the usual layer, so another program with CapsLock keys can't pass this.
    LeaderHints 'i'; Start-Sleep -Milliseconds 100; Guard; TypeText 'w'
    Reload "taskbar = false`nocr_when_empty = false`nlayer = on`nlayer_keys = h=left m=z n=end x=ctrl+a j=down"
    Caps 'X' $SHIFT; TypeText 'ab'
    Check 'CapsLock + key sends a combination, without the Shift that is held' (WaitFor { (LastText) -eq 'text:ab' } 1500)
    Caps 'H'; Caps 'M'
    Check 'CapsLock + key sends another key' (WaitFor { (LastText) -eq 'text:azb' } 1500)
    function Lock { Down 0x2D; Start-Sleep -Milliseconds 30; Down $CAPS; Up $CAPS; Up 0x2D }
    $lock = [Console]::CapsLock; Lock; $flipped = WaitFor { [Console]::CapsLock -ne $lock } 1000; Lock
    Check 'Insert and CapsLock is the usual CapsLock' ($flipped -and (WaitFor { [Console]::CapsLock -eq $lock } 1000))
    Caps 'N'; Caps 'H' $SHIFT; TypeText 'h'
    Check 'Shift counts for arrows, and letters are letters again' (WaitFor { (LastText) -eq 'text:azh' } 1500)
    Hints; Down $CAPS; Up $CAPS
    Check 'a tap on CapsLock is Esc and closes the hints' ((WaitFor { -not (OverlayVisible) } 1000) -and -not [Console]::CapsLock)
    $n = Count 'context:First'; $shown = ShownCount; $l = LabelOf 'Alpha'; Hints; TypeLabel $l $SHIFT; WaitShown ($shown + 1)
    Down $CAPS; Tap ([byte][char]'J'); Up $CAPS; Start-Sleep -Milliseconds 60; Tap $ENTER
    Check 'arrows of the layer do so too' (WaitFor { (Count 'context:First') -eq $n + 1 } 1500)
    $n = Count 'click:Alpha'; $shown = ShownCount; Leader ''; Tap $DOWN; Start-Sleep -Milliseconds 60; Tap $ENTER; WaitShown $shown; TypeLabel $l
    Check 'arrows and Enter choose in the leader list' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    $n = Count 'click:Alpha'; Hints; Tap $SLASH; TypeText 'alph'; Caps 'J'; Tap $ENTER
    Check 'layer keys work in the search too' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    Reload "taskbar = false`nocr_when_empty = false"
    LeaderHints 'i'; Start-Sleep -Milliseconds 100; Caps 'M'; TypeText 'k'; [void](WaitFor { (LastText) -like '*k*' } 1500)
    Check 'the layer can be turned off' ((LastText) -like '*k*' -and ((LastText) -replace '[^z]').Length -eq 1)
    $saved = Get-Content -Raw "$dir\config.letters"
    Check 'the letters of items are kept, but not their names' ($saved -match '(?m)^\[pwsh Clickable\]' -and $saved -notmatch 'Alpha')
    #endregion
    #region grid
    # The keys that lead to an item in the grid: the cell its middle is in, a few times.
    function GridPath($name) {
        $row = @(& $Exe --config $config --dump $hwnd | ForEach-Object { $_ }) -match "`t$name`t"
        $a = [int[]]([regex]::Matches("$row".Split("`t")[3], '-?\d+').Value); $at = (($a[0] + $a[2]) / 2), (($a[1] + $a[3]) / 2)
        $r = [int[]]::new(4); [void][W.U]::GetWindowRect($hwnd, $r); $area = [double[]]$r; $path = ''
        foreach ($i in 1..3) {
            $w = ($area[2] - $area[0]) / 3; $h = ($area[3] - $area[1]) / 3
            $x = [Math]::Floor(($at[0] - $area[0]) / $w); $y = [Math]::Floor(($at[1] - $area[1]) / $h)
            $path += 'qweasdzxc'[$y * 3 + $x]
            $area = ($area[0] + $x * $w), ($area[1] + $y * $h), ($area[0] + ($x + 1) * $w), ($area[1] + ($y + 1) * $h)
        }
        $path
    }
    $path = GridPath 'Alpha'; $n = Count 'click:Alpha'; Leader "g$path"; Start-Sleep -Milliseconds 60; Tap $SPACE
    Check 'leader, g clicks a place through the grid' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    $path = GridPath 'One'; $n = Count 'double:One'; Leader "g$path"; Start-Sleep -Milliseconds 60; Down $CTRL; Tap $SPACE; Up $CTRL
    Check 'Ctrl+Space double-clicks in the grid, although it is the leader key' (WaitFor { (Count 'double:One') -eq $n + 1 } 1500)
    Start-Sleep -Milliseconds 200
    Check 'and does not open the leader panel' (-not (OverlayVisible))
    Leader ''; $open = OverlayVisible; Down $CTRL; Tap $SPACE; Up $CTRL
    Check 'the leader key still closes its own panel' ($open -and (WaitFor { -not (OverlayVisible) } 1000))
    #endregion
    #region sequences
    Reload "taskbar = false`nocr_when_empty = false`nsequence = N | Test | click `"Alpha`" click `"Editor`" ctrl+a type `"Ґanok 1`" wait 50 shift+home`nsequence = z | Nothing | click `"Nowhere`" type `"never`""
    $n = Count 'click:Alpha'; Leader 'N'
    Check 'a sequence clicks by name, presses keys and types' (WaitFor { (Count 'click:Alpha') -eq $n + 1 -and (LastText) -eq 'text:Ґanok 1' } 4000)
    Leader 'z'
    Check 'a sequence stops when an item is missing' ((WaitFor { (Lines $log) -contains 'sequence stopped' } 5000) -and (LastText) -notlike '*never*')
    Reload "taskbar = false`nocr_when_empty = false"
    #endregion
    #region layout
    $ukrainian = @((Get-WinUserLanguageList).LanguageTag -like 'uk*').Count
    if ($canCopy -and $ukrainian) {
        Set-Clipboard 'before'; LeaderHints 'i'; Start-Sleep -Milliseconds 100; Down $CTRL; Tap ([byte][char]'A'); Up $CTRL; TypeText 'ghbdsn'
        [void](WaitFor { (LastText) -eq 'text:ghbdsn' } 1500); Down $CTRL; Tap ([byte][char]'A'); Up $CTRL
        Leader 't'
        Check 'leader, t fixes text typed in the wrong layout' (WaitFor { (LastText) -eq 'text:привіт' } 2500)
        Start-Sleep -Milliseconds 400
        # Every press goes on to the next layout, and in the end back to the first one.
        function Settled { do { $now = LastText; Start-Sleep -Milliseconds 400 } while ((LastText) -ne $now) }
        foreach ($i in 1..4) { if ((LastText) -ne 'text:ghbdsn') { $was = LastText; Leader 't'; [void](WaitFor { (LastText) -ne $was } 1500); Settled } }
        Check 'and pressed again, tries the others and goes back' ((LastText) -eq 'text:ghbdsn')
        Check 'the clipboard is as before' ((Get-Clipboard -Raw) -eq 'before')
        $languages = [Windows.Forms.InputLanguage]::InstalledInputLanguages
        $use = { param($name) [void][W.U]::PostMessage($hwnd, 0x50, 0, @($languages | Where-Object { $_.Culture.Name -like $name })[0].Handle); Start-Sleep -Milliseconds 200 }
        & $use 'uk*'; $n = Count 'click:Alpha'; Hints; Tap $SLASH; TypeText 'alph'; Tap $ENTER
        Check 'search finds a name typed in the wrong layout' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
        & $use 'en*'
    } else { 'SKIP  the keyboard layout, because there is no Ukrainian one or the clipboard is in use' }
    #endregion
    #region notices
    powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$here\toast.ps1"
    # Another program's notification may be showing, and ours comes after it.
    $ours = WaitFor {
        $h = [IntPtr]::Zero
        while (($h = [W.U]::FindWindowEx([IntPtr]::Zero, $h, 'Windows.UI.Core.CoreWindow', [NullString]::Value)) -ne 0) {
            if ([W.U]::IsWindowVisible($h) -and "$(& $Exe --config $config --dump $h 2>$null | ForEach-Object { $_ })" -like '*wJump test*Dismiss*') { return $true }
        }
        $false
    } 12000
    if ($ours) {
        Start-Sleep -Milliseconds 700 # it slides in
        if ($canCopy) {
            Set-Clipboard 'before'; Leader 'C'
            Check 'leader, C copies the login code in a notification' (WaitFor { (Get-Clipboard -Raw) -eq '482913' } 1500)
            Check 'and keeps it out of the log' (-not (Get-Content -Raw $log).Contains('482913'))
            Start-Sleep -Milliseconds 200
        }
        LeaderHints 'n'
        Tap $SLASH; TypeText 'dismiss'; Tap $ENTER
        [void](WaitFor { [W.U]::GetForegroundWindow() -ne $hwnd } 1000)
        Check 'after a notification the window has the focus again' (WaitFor { [W.U]::GetForegroundWindow() -eq $hwnd } 2500)
        $gone = { @(Lines $log | Where-Object { $_ -like 'no hints: No notification*' }).Count }
        $n = & $gone; Leader 'n'
        Check 'a notification can be dismissed' (WaitFor { (& $gone) -gt $n } 1500)
    } else { 'SKIP  notifications, because Windows does not show ours now (do not disturb?)' }

    if ($canCopy) {
        powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$here\toast.ps1" -Quiet
        Start-Sleep -Milliseconds 700
        Set-Clipboard 'before'; Leader 'C'
        Check 'leader, C finds the code of a notification that is gone' (WaitFor { (Get-Clipboard -Raw) -eq '735210' } 4000)
        Check 'and closes their list again' (WaitFor { (Active) -eq $hwnd } 1500)
        Start-Sleep -Milliseconds 300
    }
    $n = ShownCount; Leader 'H'
    if (WaitFor { (ShownCount) -gt $n } 4000) {
        $stays = (Lines $log) -like 'shown History*'; Start-Sleep -Milliseconds 300; $open = (OverlayVisible) -and (Active) -ne $hwnd; Tap $ESC
        Check 'leader, H shows the last notifications, with hints' ($stays -and $open)
        Check 'Esc closes them, and the window has the focus again' (WaitFor { (Active) -eq $hwnd -and -not (OverlayVisible) } 1500)
    } else { Check 'without notifications, it says so' ([bool](@(Lines $log) -like 'no hints: There are no notifications*')); [void](WaitFor { (Active) -eq $hwnd } 1500) }
    #endregion
    #region items
    $l = LabelOf 'Alpha'

    # A number, so the labels of the other items stay as they are.
    LeaderHints 'k'; TypeLabel $l; Start-Sleep -Milliseconds 60; Tap ([byte][char]'7')
    Check 'leader, k gives an item a key' ((WaitFor { (Lines $log) -contains 'key of an item Ok(())' } 1500) -and (WaitFor { (Get-Content -Raw "$dir\config.letters") -match '(?m)^3 [0-9a-f]+ 7 0' } 1500))
    $n = Count 'click:Alpha'; Hints; Tap ([byte][char]'7')
    Check 'which is its hint from then on' (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500)
    LeaderHints 'k'; Tap ([byte][char]'7'); Start-Sleep -Milliseconds 60; Tap 8; [void](WaitFor { @((Lines $log) -eq 'key of an item Ok(())').Count -eq 2 } 1500)
    $free = LabelOf 'Alpha'; $n = Count 'click:Alpha'; Hints; TypeLabel $free
    Check 'and can be taken away' ($free -ne '7' -and (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500))
    # From the text field to a button and back.
    LeaderHints 'i'; Start-Sleep -Milliseconds 100; Hints; TypeLabel $l; Start-Sleep -Milliseconds 200; Guard; Leader 'o'; Start-Sleep -Milliseconds 300; Guard; TypeText 'z'
    Check 'leader, o goes back to the text field' (WaitFor { (LastText) -like '*z*' } 1500)

    LeaderHints 'c'; TypeLabel $l
    Check 'leader, c middle-clicks' (Saw 'middle:Alpha')
    [void][W.U]::SetCursorPos(5, 5); Start-Sleep -Milliseconds 100; $n = Count 'hover:Alpha'; $clicks = Count 'click:Alpha'
    LeaderHints 'h'; TypeLabel $l
    Check 'leader, h only moves the mouse there' ((WaitFor { (Count 'hover:Alpha') -gt $n } 1500) -and (Count 'click:Alpha') -eq $clicks)
    $a = [Drawing.Point]::Empty; $b = $a; [void][W.U]::GetCursorPos([ref]$a)
    Leader 'ml'; Start-Sleep -Milliseconds 100; [void][W.U]::GetCursorPos([ref]$b)
    Tap $SPACE; $clicked = WaitFor { (Count 'click:Alpha') -eq $clicks + 1 } 1500; Tap $ESC
    Check 'mouse mode moves and clicks' ($clicked -and $b.X -gt $a.X -and $b.Y -eq $a.Y)
    if ($canCopy) {
        Set-Clipboard 'before'; LeaderHints 'y'; TypeLabel $l
        Check 'leader, y copies the text of an item' (WaitFor { (Get-Clipboard -Raw) -eq 'Alpha' } 1500)
    } else { 'SKIP  copying, because the clipboard holds something that is not text' }
    #endregion
    #region windows
    $firstLeft = Left $hwnd
    $second = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-File', "`"$here\target.ps1`"", '-Out', "`"$dir\second.txt`"", '-Title', '"Quokka window"'
    if (-not (WaitFor { (Lines "$dir\second.txt") -like 'hwnd:*' } 15000)) { throw 'second window did not open' }
    $other = [IntPtr][long](@(Lines "$dir\second.txt") -like 'hwnd:*')[0].Substring(5)
    FocusTarget; Leader 'wmz'; Start-Sleep -Milliseconds 100
    Leader 'wH'
    Check 'window snaps to the left half' (WaitFor { (Left $hwnd) -lt $firstLeft -and (Left $hwnd) -lt 20 } 1500)
    Leader 'wc'
    Check 'window goes to the center' (WaitFor { (Left $hwnd) -gt 20 } 1500)
    $r = [int[]]::new(4); $old4 = [int[]]::new(4); [void][W.U]::GetWindowRect($hwnd, $old4)
    Leader 'wr'; Start-Sleep -Milliseconds 100; Tap ([byte][char]'L'); Start-Sleep -Milliseconds 60; Down $SHIFT; Tap ([byte][char]'K'); Start-Sleep -Milliseconds 40; Up $SHIFT
    $stepped = WaitFor { [void][W.U]::GetWindowRect($hwnd, $r); $r[0] -gt $old4[0] -and $r[1] -eq $old4[1] -and ($r[2] - $r[0]) -eq ($old4[2] - $old4[0]) -and $r[3] -lt $old4[3] } 1500
    Tap $ESC
    Check 'leader, w, r moves the window and makes it shorter in steps' ($stepped -and (WaitFor { -not (OverlayVisible) } 1000))
    Leader 'wb'
    Check 'window goes to the bottom left quarter' (WaitFor { [void][W.U]::GetWindowRect($hwnd, $r); $r[0] -lt 20 -and $r[1] -gt 200 } 1500)
    Leader 'wH'; [void](WaitFor { [void][W.U]::GetWindowRect($hwnd, $r); $r[1] -lt 20 } 1500)
    LeaderPalette 'quokka'
    Check 'the palette goes to a window by name' (WaitFor { (Active) -eq $other } 1500)
    $hwnd = $other; Leader 'o'
    Check 'leader, o goes back to the window before' (WaitFor { (Active) -eq $first } 1500)
    $hwnd = $first; Leader 'o'
    Check 'and pressed again, returns' (WaitFor { (Active) -eq $other } 1500)
    # All windows are saved, so they only go back to where they are now.
    $was = [int[]]::new(4); [void][W.U]::GetWindowRect($first, $was); $hwnd = $other; Leader 'wS'; Start-Sleep -Milliseconds 60; Tap ([byte][char]'Q')
    Check 'leader, w, S saves where the windows are, without their titles' ((WaitFor { Test-Path "$dir\config.windows" } 1500) -and (Get-Content -Raw "$dir\config.windows") -notmatch 'Quokka')
    $hwnd = $first; FocusTarget; Leader 'wL'; [void](WaitFor { (Left $first) -gt 300 } 1500)
    Leader 'ww'; Start-Sleep -Milliseconds 60; Tap ([byte][char]'Q')
    $now = [int[]]::new(4)
    Check 'leader, w, w puts them back, the one in front too' (WaitFor { [void][W.U]::GetWindowRect($first, $now); "$now" -eq "$was" -and (Active) -eq $other } 2500)
    $hwnd = $other; Leader 'wL'
    Check 'window snaps to the right half' (WaitFor { (Left $other) -gt (Left $first) + 300 } 1500)
    Start-Sleep -Milliseconds 300; Leader 'wh'
    Check 'leader, w, h goes to the window on the left' (WaitFor { (Active) -eq $first } 1500)
    $hwnd = $first; Leader 'wl'
    Check 'leader, w, l goes to the window on the right' (WaitFor { (Active) -eq $other } 1500)
    $hwnd = $other; Leader "'z"
    Check 'a mark brings its window back' (WaitFor { (Active) -eq $first } 1500)
    $hwnd = $first; Leader 'wK'
    $big = WaitFor { [W.U]::IsZoomed($first) } 1500; Start-Sleep -Milliseconds 300; Leader 'wK'
    Check 'window maximizes and restores' ($big -and (WaitFor { -not [W.U]::IsZoomed($first) } 1500))
    LeaderPalette 'quokka'; [void](WaitFor { (Active) -eq $other } 1500); $hwnd = $other; Leader 'wJ'
    $small = WaitFor { [W.U]::IsIconic($other) } 1500; $hwnd = $first; FocusTarget; LeaderPalette 'quokka'
    Check 'window minimizes, and the palette restores it' ($small -and (WaitFor { (Active) -eq $other -and -not [W.U]::IsIconic($other) } 1500))
    # Ctrl stays down for both, as fingers do it.
    function Switch2 { Guard; Down $CTRL; Tap 0xDE; Start-Sleep -Milliseconds 80; Tap 0xDE; Up $CTRL }
    $hwnd = $other; Switch2
    $back = WaitFor { (Active) -eq $first } 1500; $hwnd = $first; Switch2
    Check 'the switcher hotkey pressed twice goes back and forth' ($back -and (WaitFor { (Active) -eq $other } 1500))
    $hwnd = $other; Guard; Down $CTRL; Tap 0xDE; Up $CTRL; Start-Sleep -Milliseconds 100; Tap ([byte][char]'Z')
    Check 'a letter in the switcher goes to its window' (WaitFor { (Active) -eq $first } 1500)
    $hwnd = $first; Leader 'b'; Start-Sleep -Milliseconds 100; Tap $ENTER; [void](WaitFor { (Active) -eq $other } 1500)
    $hwnd = $other; Leader 'wx'
    Check 'window closes' (WaitFor { -not [W.U]::IsWindow($other) } 1500)
    $hwnd = $first; FocusTarget
    #endregion
    #region together
    OpenThird
    function Count2 { @(@(Lines $more) -like 'click:*').Count }
    $was = OnTop $first; Leader 'wt'
    $changed = WaitFor { (OnTop $first) -ne $was } 1500; Leader 'wt'
    Check 'leader, w, t keeps a window on top, and no longer' ($changed -and (WaitFor { (OnTop $first) -eq $was } 1500))
    Leader 'wvx'
    Check 'leader, w, v puts two windows side by side' (WaitFor { (Left $first) -lt 20 -and (Left $wombat) -gt 300 -and (Active) -eq $first } 2000)
    $parcel = LabelOf 'Parcel'; LeaderHints 'D'; TypeLabel $parcel; Start-Sleep -Milliseconds 100; Tap ([byte][char]'X')
    $came = WaitFor { (Active) -eq $wombat } 2000; Start-Sleep -Milliseconds 300
    if ($came) { Tap $SPACE }
    Check 'leader, D drags an item into another window' ($came -and (WaitFor { (Lines $more) -contains 'dropped:parcel' } 4000))
    [void](WaitFor { (Lines $log) -like 'carried*' } 2000); Start-Sleep -Milliseconds 300; $hwnd = $first; FocusTarget
    Reload "taskbar = false`nother_windows = true`nocr_when_empty = false"
    $n = Count2; Hints; Start-Sleep -Milliseconds 400; Tap $SLASH; TypeText 'zebrawombat'; Start-Sleep -Milliseconds 100; Tap $ENTER
    Check 'hints reach another window that can be seen' (WaitFor { (Count2) -gt $n } 1500)
    Start-Sleep -Milliseconds 200; $hwnd = $first; FocusTarget
    Reload "taskbar = false`nother_windows = false`nalt_tab = on"
    Guard; Down $ALT; Tap $TAB; Start-Sleep -Milliseconds 200; $list = OverlayVisible; Tap ([byte][char]'X'); Start-Sleep -Milliseconds 100; Up $ALT
    Check 'Alt+Tab opens our list, and a letter goes to its window' ($list -and (WaitFor { (Active) -eq $wombat } 1500))
    Start-Sleep -Milliseconds 200; $hwnd = $wombat; Guard; Down $ALT; Tap $TAB; Start-Sleep -Milliseconds 200; Up $ALT
    Check 'letting go of Alt goes to the last window' (WaitFor { (Active) -eq $first } 1500)
    Reload "taskbar = false`nother_windows = false`nswitch_hotkey = alt+``"
    $BACKTICK = 0xC0
    $hwnd = $wombat; FocusTarget; $hwnd = $first; FocusTarget; Start-Sleep -Milliseconds 200
    Guard; Down $ALT; Tap $BACKTICK; Start-Sleep -Milliseconds 200; $list = OverlayVisible; Up $ALT
    Check 'a switcher hotkey with Alt goes to the last window once Alt is up' ($list -and (WaitFor { (Active) -eq $wombat } 1500) -and -not (OverlayVisible))
    $hwnd = $first; FocusTarget; Start-Sleep -Milliseconds 200
    Guard; Down $ALT; foreach ($i in 1..3) { Tap $BACKTICK; Start-Sleep -Milliseconds 80 }
    Down $SHIFT; foreach ($i in 1, 2) { Tap $BACKTICK; Start-Sleep -Milliseconds 80 }; Up $SHIFT; $list = OverlayVisible; Up $ALT
    Check 'pressed again it goes on, and with Shift back' ($list -and (WaitFor { (Active) -eq $wombat } 1500))
    $hwnd = $first; FocusTarget; Start-Sleep -Milliseconds 200
    Guard; Down $ALT; foreach ($i in 1, 2) { Tap $BACKTICK; Start-Sleep -Milliseconds 80 }; Up $ALT; Start-Sleep -Milliseconds 400
    Check 'twice goes to the window before the last one' ((Active) -notin $first, $wombat)
    Reload "taskbar = false`nother_windows = false"
    $hwnd = $first; FocusTarget; $was = Place $first
    Leader 'wz'; Start-Sleep -Milliseconds 900; Tap ([byte][char]'6'); Start-Sleep -Milliseconds 500; Tap ([byte][char]'2') # the first ones can have windows of the user in them
    Check 'leader, w, z opens the layouts of Windows, which a number chooses' (WaitFor { (Place $first) -ne $was } 2500)
    Start-Sleep -Milliseconds 700; if ((Active) -ne $first) { Tap $ESC }
    $hwnd = $first; FocusTarget
    Guard; Down $CTRL; Tap 0xDE; Up $CTRL; Start-Sleep -Milliseconds 150
    Down $SHIFT; Tap ([byte][char]'X'); Start-Sleep -Milliseconds 40; Up $SHIFT
    $gone = WaitFor { -not [W.U]::IsWindow($wombat) } 1500; Start-Sleep -Milliseconds 300
    Check 'Shift and a letter closes a window from the switcher, and the list stays' ($gone -and (OverlayVisible))
    if (OverlayVisible) { Tap $ESC }
    Check 'Esc closes the list' (WaitFor { -not (OverlayVisible) } 1000)
    $hwnd = $first; FocusTarget
    #endregion
    #region screens
    $screens = @([Windows.Forms.Screen]::AllScreens | Sort-Object { $_.Bounds.X }, { $_.Bounds.Y })
    if ($screens.Count -lt 2) { 'SKIP  several screens (there is only one)' } else {
        # The visible part of a window, without its border.
        function Frame($h) { $r = [int[]]::new(4); [void][W.U]::GetFrame($h, 9, $r, 16); , $r }
        function ScreenOf($h) { $r = Frame $h; $x = ($r[0] + $r[2]) / 2; $y = ($r[1] + $r[3]) / 2; $screens | Where-Object { $_.Bounds.Contains($x, $y) } }
        function Near($r, $x, $y, $x2, $y2) { [Math]::Max([Math]::Max([Math]::Abs($r[0] - $x), [Math]::Abs($r[1] - $y)), [Math]::Max([Math]::Abs($r[2] - $x2), [Math]::Abs($r[3] - $y2))) -le 4 }
        function Within($r, $screen) { $b = $screen.Bounds; $r[0] -ge $b.Left -and $r[1] -ge $b.Top -and $r[2] -le $b.Right -and $r[3] -le $b.Bottom }
        function Overlay { $r = [int[]]::new(4); [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), $r); , $r }
        $plain = "taskbar = false`nother_windows = false`nocr_when_empty = false`nbar_shadow = false`nhint_shadow = false"
        Reload $plain
        foreach ($round in 1..$screens.Count) {
            $from = ScreenOf $first; Leader 'wo'
            $moved = WaitFor { $now = ScreenOf $first; $now -and $now.DeviceName -ne $from.DeviceName } 1500; Start-Sleep -Milliseconds 400
            $on = ScreenOf $first; $a = $on.WorkingArea; $name = "screen $([array]::IndexOf($screens, $on) + 1)"
            Check "leader, w, o moves the window to $name" $moved
            $l = LabelOf 'Alpha'; $n = Count 'click:Alpha'; Hints; $in = Within (Overlay) $on; TypeLabel $l
            Check "${name}: a hint clicks its button" ($in -and (WaitFor { (Count 'click:Alpha') -eq $n + 1 } 1500))
            $n = Count 'double:One'; $l = LabelOf 'One'; Hints; TypeLabel $l $CTRL
            Check "${name}: also a double-click on a small item" (WaitFor { (Count 'double:One') -eq $n + 1 } 1500)
            foreach ($keys in '', 'w', 'b') { Leader $keys; Start-Sleep -Milliseconds 150; $o = Overlay; $ok = (OverlayVisible) -and (Within $o $on); Tap $ESC; [void](WaitFor { -not (OverlayVisible) } 1000)
                Check "${name}: the list after leader $keys is there, on that screen" $ok }
            Leader 'wH'
            $fills = WaitFor { Near (Frame $first) $a.Left $a.Top ($a.Left + $a.Width / 2) $a.Bottom } 1500
            if ($Sharp) { Check "${name}: the left half fills it exactly" $fills }
            if ($Sharp -and -not $fills) { "      is $(Frame $first), screen $a" }
            Leader 'wn'
            $fills = WaitFor { Near (Frame $first) ($a.Left + $a.Width / 2) ($a.Top + $a.Height / 2) $a.Right $a.Bottom } 1500
            if ($Sharp) { Check "${name}: so does the bottom right quarter" $fills }
            if ($Sharp -and -not $fills) { "      is $(Frame $first), screen $a" }
            Leader 'wc'; Start-Sleep -Milliseconds 400
            Leader 'wK'; [void](WaitFor { [W.U]::IsZoomed($first) } 1500); Start-Sleep -Milliseconds 300; Leader 'wo'
            $big = WaitFor { [W.U]::IsZoomed($first) -and (ScreenOf $first).DeviceName -ne $on.DeviceName } 2000; Start-Sleep -Milliseconds 400
            $full = Near (Frame $first) (ScreenOf $first).WorkingArea.Left (ScreenOf $first).WorkingArea.Top (ScreenOf $first).WorkingArea.Right (ScreenOf $first).WorkingArea.Bottom
            Check "${name}: a maximized window goes to the next one and fills it" ($big -and $full)
            foreach ($i in 2..$screens.Count) { Leader 'wo'; Start-Sleep -Milliseconds 700 }
            Leader 'wK'; [void](WaitFor { -not [W.U]::IsZoomed($first) } 1500); Leader 'wc'; Start-Sleep -Milliseconds 300
        }
        # One window on each of the first two screens.
        while ((ScreenOf $first).DeviceName -ne $screens[0].DeviceName) { Leader 'wo'; Start-Sleep -Milliseconds 500 }
        OpenThird; $hwnd = $wombat; FocusTarget
        while ((ScreenOf $wombat).DeviceName -ne $screens[1].DeviceName) { Leader 'wo'; Start-Sleep -Milliseconds 500 }
        Leader 'wh'
        Check 'leader, w, h goes to a window on the screen to the left' (WaitFor { (Active) -eq $first } 1500)
        FocusTarget; if ((Active) -ne $first) { $hwnd = $first; FocusTarget }; $hwnd = $first; FocusTarget; Leader 'wl'
        Check 'leader, w, l goes to one on the screen to the right' (WaitFor { (Active) -eq $wombat } 1500)
        $hwnd = $first; FocusTarget; $l = LabelOf 'Parcel'; LeaderHints 'D'; TypeLabel $l; Start-Sleep -Milliseconds 100; Tap ([byte][char]'X')
        $came = WaitFor { (Active) -eq $wombat } 2000; Start-Sleep -Milliseconds 300; if ($came) { Tap $SPACE }
        Check 'an item is dragged to a window on another screen' ($came -and (WaitFor { (Lines $more) -contains 'dropped:parcel' } 4000))
        [void](WaitFor { (Lines $log) -like 'carried*' } 2000); Start-Sleep -Milliseconds 300; $hwnd = $first; FocusTarget
        Reload "taskbar = false`nother_windows = true`nocr_when_empty = false"
        $n = @(Lines $more) -eq 'click:Alpha'; Hints; Start-Sleep -Milliseconds 400; Tap $SLASH; TypeText 'zebrawombat'; Start-Sleep -Milliseconds 100; Tap $ENTER
        Check 'hints reach a window on another screen' (WaitFor { @(@(Lines $more) -eq 'click:Alpha').Count -gt @($n).Count } 1500)
        Reload $plain; $hwnd = $first; FocusTarget
        $was = Place $first; Leader 'wS'; Start-Sleep -Milliseconds 60; Tap ([byte][char]'Q'); [void](WaitFor { Test-Path "$dir\config.windows" } 1500)
        Leader 'wo'; Start-Sleep -Milliseconds 700; Leader 'ww'; Start-Sleep -Milliseconds 60; Tap ([byte][char]'Q')
        Check 'a saved layout brings a window back from another screen, with its size' (WaitFor { (Place $first) -eq $was } 3000)
        if ((Place $first) -ne $was) { "      was $was, is $(Place $first)" }
        Start-Sleep -Milliseconds 300; FocusTarget; $size = Frame $first; Leader 'wr'; Start-Sleep -Milliseconds 100
        foreach ($i in 1..150) { Tap ([byte][char]'L'); Start-Sleep -Milliseconds 12; if ((ScreenOf $first).DeviceName -eq $screens[1].DeviceName) { break } }
        Tap $ESC; [void](WaitFor { -not (OverlayVisible) } 1000)
        Check 'in steps, a window goes over to the next screen' ((ScreenOf $first).DeviceName -eq $screens[1].DeviceName)
        Leader 'wc'; Start-Sleep -Milliseconds 500
        while ((ScreenOf $first).DeviceName -ne $screens[0].DeviceName) { Leader 'wo'; Start-Sleep -Milliseconds 500 }
        # Both are where they were left: one on each screen.
        $hwnd = $first; FocusTarget; Leader 'we'
        $went = WaitFor { (Active) -eq $wombat } 1500; $hwnd = $wombat; if ($went) { Leader 'we' }
        Check 'leader, w, e goes to the other screen and back' ($went -and (WaitFor { (Active) -eq $first } 1500))
        $hwnd = $first; FocusTarget; Leader 'wH'; Start-Sleep -Milliseconds 500; $mine = Frame $first; $theirs = Frame $wombat; Leader 'wi'
        $ok = WaitFor { (Near (Frame $first) $theirs[0] $theirs[1] $theirs[2] $theirs[3]) -and (Near (Frame $wombat) $mine[0] $mine[1] $mine[2] $mine[3]) -and (Active) -eq $first } 2500
        if ($Sharp) { Check 'leader, w, i swaps two windows, with their sizes' $ok; if (-not $ok) { "      $mine and $theirs became $(Frame $first) and $(Frame $wombat)" } }
        else { Check 'leader, w, i swaps two windows' ((ScreenOf $first).DeviceName -eq $screens[1].DeviceName -and (ScreenOf $wombat).DeviceName -eq $screens[0].DeviceName) }
        Start-Sleep -Milliseconds 300; Leader 'wO'
        $ok = WaitFor { [W.U]::IsZoomed($first) -and (ScreenOf $first).DeviceName -eq $screens[0].DeviceName } 2000
        Check 'leader, w, O maximizes it on the other screen' $ok; Start-Sleep -Milliseconds 400
        $hwnd = $wombat; FocusTarget; Leader 'wo'; Start-Sleep -Milliseconds 700; $hwnd = $first; FocusTarget; Leader 'wi'
        $ok = WaitFor { [W.U]::IsZoomed($wombat) -and -not [W.U]::IsZoomed($first) -and (ScreenOf $wombat).DeviceName -eq $screens[0].DeviceName -and (ScreenOf $first).DeviceName -eq $screens[1].DeviceName -and (Active) -eq $first } 2500
        Check 'swapped with a maximized one, the other is maximized then' $ok; Start-Sleep -Milliseconds 400
        $hwnd = $wombat; FocusTarget; Leader 'wK'; Start-Sleep -Milliseconds 400; Leader 'wo'; Start-Sleep -Milliseconds 600; $hwnd = $first; FocusTarget
        while ((ScreenOf $first).DeviceName -ne $screens[0].DeviceName) { Leader 'wo'; Start-Sleep -Milliseconds 500 }
        $a = $screens[0].WorkingArea; $half = $a.Left + $a.Width / 2; Leader 'wvx'
        $ok = WaitFor { (Near (Frame $first) $a.Left $a.Top $half $a.Bottom) -and (Near (Frame $wombat) $half $a.Top $a.Right $a.Bottom) } 2500
        Check 'side by side brings the other window over, both fill their half' $ok
        if (-not $ok) { "      $(Frame $first) and $(Frame $wombat), screen $a" }
        $third.Kill(); $hwnd = $first; FocusTarget
    }
    #endregion
    #region parts
    $n = ShownCount; Hints; $all = @(Lines $log | Where-Object { $_ -like 'shown*' })[-1]; Tap $ESC; Start-Sleep -Milliseconds 100
    Leader 'F'; Start-Sleep -Milliseconds 80; $n = ShownCount; Guard; Tap ([byte][char]'Q'); WaitShown $n
    $part = @(Lines $log | Where-Object { $_ -like 'shown*' })[-1]; Tap $ESC; Start-Sleep -Milliseconds 100
    $count = { [int]($args[0] -replace '.*elements=(\d+).*', '$1') }
    Check 'leader, F shows hints only in one part' ((& $count $part) -gt 0 -and (& $count $part) -lt (& $count $all))
    $alpha = LabelOf 'Alpha'; $reports = [IO.Path]::ChangeExtension($config, 'reports')
    LeaderHints 'R'; TypeLabel $alpha
    Check 'leader, R notes a wrong hint, without its name' ((WaitFor { "$(Lines $reports)" -like '*wrong: 50000*named invokable*' } 2000) -and "$(Lines $reports)" -notlike '*Alpha*')
    LeaderHints 'R'; Tap $SPACE; Start-Sleep -Milliseconds 80; Guard; Tap $SPACE
    Check 'leader, R, Space notes a missing one' (WaitFor { "$(Lines $reports)" -match 'missing \| at (49|50)% (49|50)% ' } 2000)
    OpenThird; Leader 'wvx'; [void](WaitFor { (Left $wombat) -gt 300 -and (Active) -eq $first } 2000); Start-Sleep -Milliseconds 300
    LeaderHints 'i'; TypeText 'A'; Start-Sleep -Milliseconds 200
    foreach ($case in @('Alpha', $events, 'in the same window'), @('Zebrawombat', $more, 'in another window')) {
        $before = [Drawing.Point]::Empty; [void][W.U]::GetCursorPos([ref]$before); $was = LastText
        LeaderHints 'O'; Tap $SLASH; Start-Sleep -Milliseconds 60; Guard; TypeText $case[0]; Start-Sleep -Milliseconds 60; Tap $ENTER
        $clicked = WaitFor { (Lines $case[1]) -contains 'click:Alpha' } 2000
        [void](WaitFor { @(Lines $log)[-1] -eq 'came back' } 1500); Start-Sleep -Milliseconds 300
        $now = [Drawing.Point]::Empty; [void][W.U]::GetCursorPos([ref]$now)
        Guard; TypeText 'k'
        Check "leader, O clicks $($case[2]) and comes back to the text" ($clicked -and $now -eq $before -and (WaitFor { (LastText) -ne $was -and (LastText) -like '*k*' } 1500))
    }
    $third.Kill(); $hwnd = $first; FocusTarget
    #endregion
    #region icons
    Leader 'j'; Start-Sleep -Milliseconds 100; Tap ([byte][char]'J'); Start-Sleep -Milliseconds 100; Tap ([byte][char]'K'); Start-Sleep -Milliseconds 100
    $stays = OverlayVisible; if ($stays) { Tap $ESC }
    Check 'the list for the volume stays until Esc' ($stays -and (WaitFor { -not (OverlayVisible) } 1000))
    function Icons { [W.U]::IsWindowVisible([W.U]::FindWindowEx(0, 0, 'TopLevelWindowForOverflowXamlIsland', [NullString]::Value)) }
    Leader 'u'
    if (WaitFor { @(Lines $log) -like 'shown HiddenIcons*' } 2500) {
        $open = Icons; Start-Sleep -Milliseconds 400; $stays = OverlayVisible; if ($stays) { Tap $ESC }
        Check 'leader, u shows the hidden icons, with hints' ($open -and $stays)
        Check 'Esc closes them, and the window has the focus again' (WaitFor { -not (Icons) -and (Active) -eq $first } 1500)
    } else { Check 'without hidden icons, it says so' (@(Lines $log) -like 'no hints: No hidden icons*') }
    $hwnd = $first; FocusTarget
    #endregion
    #region launcher
    # Starts only the character map of Windows, and closes only the ones it started.
    if (Get-Process charmap -ErrorAction Ignore) { 'SKIP  the launcher: the character map is open already' } else {
        function Launch($text, $mod) {
            Guard; $n = ShownCount
            Down $CTRL; Down $SHIFT; Tap $SPACE; Up $SHIFT; Up $CTRL; WaitShown $n
            TypeText $text; Start-Sleep -Milliseconds 60
            if ($mod) { Down $mod }; Tap $ENTER; if ($mod) { Start-Sleep -Milliseconds 40; Up $mod }
        }
        function Maps { @(Get-Process charmap -ErrorAction Ignore) }
        try {
            Launch 'charac'
            $started = WaitFor { (Maps).Count -eq 1 -and (Active) -eq (Maps)[0].MainWindowHandle } 5000
            Check 'the launcher starts an app, which gets the focus' $started
            if ($started) {
                $map = Active; $hwnd = $first; FocusTarget
                Launch ''
                Check 'opened again, the last used is first, and an open app is switched to' ((WaitFor { (Active) -eq $map } 2000) -and (Maps).Count -eq 1)
                FocusTarget; Launch 'ch' $SHIFT
                Check 'the letters are learned, and Shift+Enter starts it once more' (WaitFor { (Maps).Count -eq 2 } 5000)
            }
            Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`nlaunch_win = on"
            $WIN = 0x5B; $hwnd = $first; FocusTarget; Guard; $n = ShownCount
            Tap $WIN; $opened = WaitFor { (ShownCount) -gt $n } 2000; Start-Sleep -Milliseconds 300
            Check 'a tap on Win opens the launcher and not the Start menu' ($opened -and (OverlayVisible) -and (Active) -eq $first)
            Tap $WIN; Check 'and closes it' ((WaitFor { -not (OverlayVisible) } 1000) -and (Active) -eq $first)
            $n = ShownCount; Guard; Down $WIN; Tap 0x87; Up $WIN; Start-Sleep -Milliseconds 300 # F24, which means nothing
            Check 'Win and another key is no tap, and no key stays down' ((ShownCount) -eq $n -and [W.U]::GetAsyncKeyState($WIN) -ge 0)
            Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"
            # The letters themselves depend on the keyboard layout.
            Check 'what was started is remembered' (WaitFor { (Lines "$dir\config.launcher") -match '^typed\t\d+\t\w{6}\t.*charmap' } 1500)
        } finally { Maps | Stop-Process; $hwnd = $first; [void](WaitFor { (Maps).Count -eq 0 } 2000); FocusTarget }
        if (-not $canCopy) { 'SKIP  sums and files: the clipboard has something that could not be put back' } else {
            Set-Clipboard 'before'; Launch '10 km in m'
            Check 'the result of a sum is copied' (WaitFor { (Get-Clipboard -Raw) -eq '10000 m' } 1500)
        }
        # A file of our own, which writes another one when it is opened.
        $file = Join-Path (New-Object -ComObject Shell.Application).NameSpace('shell:Downloads').Self.Path 'wjumpe2e file.cmd'
        if (Test-Path $file) { 'SKIP  files: there is one with this name already' } else {
            try {
                Set-Content $file "@echo opened> `"$dir\opened.txt`""
                FocusTarget; Guard; $n = ShownCount
                Down $CTRL; Down $SHIFT; Tap $SPACE; Up $SHIFT; Up $CTRL; WaitShown $n
                TypeText 'downloads wjumpe2e'; [void](WaitFor { (Lines $log) -match '^files=[1-9]' } 3000); Start-Sleep -Milliseconds 300
                Tap $ENTER
                Check 'the launcher finds a new download and opens it' (WaitFor { Test-Path "$dir\opened.txt" } 3000)
            } finally { Remove-Item -LiteralPath $file -ErrorAction Ignore; Start-Sleep -Milliseconds 300; FocusTarget }
        }
    }
    #endregion
    #region dock
    # On the main screen only. The window that is active when the dock comes is number 1.
    function Bar { [W.U]::FindWindow('wJumpDock', [NullString]::Value) }
    function BarShows { $b = Bar; $b -ne 0 -and [W.U]::IsWindowVisible($b) }
    function WorkTop { [Windows.Forms.SystemInformation]::WorkingArea.Top }
    function DockTab { Guard; Down $CTRL; Tap $SPACE; Up $CTRL; Start-Sleep -Milliseconds 80; Tap $TAB; Start-Sleep -Milliseconds 80 }
    $before = WorkTop; $base = "taskbar = false`nother_windows = false`nocr_when_empty = false"
    Check 'without the setting there is no dock' ((Bar) -eq 0)
    Reload "$base`ndock = on"
    $r = [int[]]::new(4); $shown = WaitFor { BarShows } 3000; [void][W.U]::GetWindowRect((Bar), $r)
    Check 'the dock takes its strip of the screen, and not the focus' ($shown -and (WaitFor { (WorkTop) -eq $r[3] } 2000) -and (WorkTop) -gt $before -and (Active) -eq $first)
    Leader 'wK'; $f = [int[]]::new(4)
    Check 'a maximized window ends below it' (WaitFor { [void][W.U]::GetFrame($first, 9, $f, 16); [W.U]::IsZoomed($first) -and $f[1] -eq $r[3] } 2000)
    Leader 'wK'; [void](WaitFor { -not [W.U]::IsZoomed($first) } 1500)
    $second = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-File', "`"$here\target.ps1`"", '-Out', "`"$dir\second.txt`"", '-Title', '"Quokka window"'
    if (-not (WaitFor { (Lines "$dir\second.txt") -like 'hwnd:*' } 15000)) { throw 'second window did not open' }
    $other = [IntPtr][long](@(Lines "$dir\second.txt") -like 'hwnd:*')[0].Substring(5)
    $hwnd = $other; FocusTarget; Start-Sleep -Milliseconds 300
    Leader '1'; Check 'leader and a number go to that window' (WaitFor { (Active) -eq $first } 1500)
    $hwnd = $first; FocusTarget; Start-Sleep -Milliseconds 300
    DockTab; $walks = OverlayVisible; Tap $ENTER
    Check 'Tab walks along it, beginning at the active window' ($walks -and (WaitFor { -not (OverlayVisible) } 1000) -and (Active) -eq $first)
    DockTab; Tap 0x4C; Tap 0x48; Tap $ESC
    Check 'Esc leaves it' ((WaitFor { -not (OverlayVisible) } 1000) -and (Active) -eq $first)
    $hwnd = $other; FocusTarget; Start-Sleep -Milliseconds 300
    [void][W.U]::SetCursorPos($r[0] + 30, ($r[1] + $r[3]) / 2); Start-Sleep -Milliseconds 100
    [W.U]::mouse_event(2, 0, 0, 0, 0); [W.U]::mouse_event(4, 0, 0, 0, 0)
    Check 'a click on a window there goes to it' (WaitFor { (Active) -eq $first } 1500)
    # The other window wants the user, as with a new message.
    function Ambers { # in the whole strip, as each look has the sign somewhere else
        $all = [Drawing.Bitmap]::new($r[2] - $r[0], $r[3] - $r[1]); $g = [Drawing.Graphics]::FromImage($all)
        $g.CopyFromScreen($r[0], $r[1], 0, 0, $all.Size); $g.Dispose()
        $bits = $all.LockBits([Drawing.Rectangle]::new(0, 0, $all.Width, $all.Height), 'ReadOnly', 'Format32bppRgb')
        $pixels = [int[]]::new($all.Width * $all.Height); [Runtime.InteropServices.Marshal]::Copy($bits.Scan0, $pixels, 0, $pixels.Length)
        $all.UnlockBits($bits); $all.Dispose(); $amber = [BitConverter]::ToInt32([byte[]](0x5C, 0xC5, 0xF2, 0xFF), 0); @($pixels -eq $amber).Count
    }
    function Flash($h) { $i = [int[]]::new(8); $i[0] = 32; [BitConverter]::GetBytes([long]$h).CopyTo(($b = [byte[]]::new(8)), 0); $i[2] = [BitConverter]::ToInt32($b, 0); $i[3] = [BitConverter]::ToInt32($b, 4); $i[4] = 2; $i[5] = 3; [void][W.U]::FlashWindowEx($i) }
    $hwnd = $first; FocusTarget; Start-Sleep -Milliseconds 300; $quiet = Ambers
    Flash $other; [void](WaitFor { (Ambers) -gt 20 } 1500); $flashing = Ambers
    Leader 'W'; $went = WaitFor { (Active) -eq $other } 1500
    [void](WaitFor { (Ambers) -eq 0 } 1500); $after = Ambers
    Check "a window that flashes is amber, and leader, W goes there (amber pixels: $quiet, $flashing, $after; went: $went)" ($quiet -eq 0 -and $flashing -gt 20 -and $went -and $after -eq 0)
    # The active window goes one place to the right and back, with keys.
    $hwnd = $first; FocusTarget
    DockTab; Down $SHIFT; Tap 0x4C; Up $SHIFT; Start-Sleep -Milliseconds 200; Tap $ESC
    $hwnd = $other; FocusTarget; Leader '2'; Check 'Shift+L moves a window on the dock, and its number goes with the place' (WaitFor { (Active) -eq $first } 1500)
    $hwnd = $first; FocusTarget
    DockTab; Down $SHIFT; Tap 0x48; Up $SHIFT; Start-Sleep -Milliseconds 200; Tap $ESC
    # Dragged far to the right, it is no longer the first, and that is no click.
    $hwnd = $other; FocusTarget; Start-Sleep -Milliseconds 200
    [void][W.U]::SetCursorPos($r[0] + 30, ($r[1] + $r[3]) / 2); Start-Sleep -Milliseconds 80; [W.U]::mouse_event(2, 0, 0, 0, 0)
    foreach ($i in 1..12) { [void][W.U]::SetCursorPos($r[0] + 30 + 40 * $i, ($r[1] + $r[3]) / 2); Start-Sleep -Milliseconds 30 }
    [W.U]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -Milliseconds 300; $noClick = (Active) -eq $other
    Leader '1'; Start-Sleep -Milliseconds 500; Check 'and so does dragging it, which is no click' ($noClick -and (Active) -ne $first)
    $hwnd = $first; FocusTarget
    $all = [Windows.Forms.Screen]::PrimaryScreen.Bounds; $place = [int[]]::new(4); [void][W.U]::GetWindowRect($first, $place)
    [void][W.U]::SetWindowPos($first, 0, $all.X - 14, $all.Y - 14, $all.Width + 28, $all.Height + 28, 0x14)
    $hwnd = $other; FocusTarget; Start-Sleep -Milliseconds 200; $hwnd = $first; FocusTarget
    Check 'it hides while a window fills the screen' (WaitFor { -not (BarShows) } 2000)
    [void][W.U]::SetWindowPos($first, 0, $place[0], $place[1], $place[2] - $place[0], $place[3] - $place[1], 0x14)
    $hwnd = $other; FocusTarget
    Check 'and is back after that' (WaitFor { BarShows } 2000)
    $hwnd = $first; FocusTarget
    Reload "$base`ndock = leader"
    Check 'only after the leader key: the strip is given back' ((WaitFor { (WorkTop) -eq $before } 2000) -and -not (BarShows))
    Guard; Down $CTRL; Tap $SPACE; Up $CTRL; $came = WaitFor { BarShows } 1000; Tap $ESC
    Check 'it comes with the leader key and goes with it' ($came -and (WaitFor { -not (BarShows) } 1000))
    # Starts only the character map of Windows, and closes only the one it started.
    if (Get-Process charmap -ErrorAction Ignore) { 'SKIP  pinned apps: the character map is open already' } else {
        function Maps { @(Get-Process charmap -ErrorAction Ignore) }
        try {
            Reload "$base`ndock = on`ndock_apps = Character Map`ndock_buttons = maximize: Big"; [void](WaitFor { BarShows } 2000); Start-Sleep -Milliseconds 1500
            Leader '1'; $started = WaitFor { (Maps).Count -eq 1 -and (Active) -eq (Maps)[0].MainWindowHandle } 5000
            Check 'the key of a pinned app starts it' $started
            if ($started) {
                Start-Sleep -Milliseconds 800; $map = Active; FocusTarget
                Leader '1'; Check 'and goes to it when it is open' ((WaitFor { (Active) -eq $map } 2000) -and (Maps).Count -eq 1)
                FocusTarget
            }
        } finally { Maps | Stop-Process; [void](WaitFor { (Maps).Count -eq 0 } 2000); FocusTarget }
    }
    [void][W.U]::SetCursorPos($all.X + 500, $all.Y + 300); Reload "$base`ndock = auto"
    function BarHeight { [void][W.U]::GetWindowRect((Bar), $r); $r[3] - $r[1] }
    Check 'one that hides leaves only its edge, and no strip is taken' ((WaitFor { (BarShows) -and (BarHeight) -le 4 } 2000) -and (WorkTop) -eq $before)
    [void][W.U]::SetCursorPos($all.X + 700, $all.Y); [W.U]::mouse_event(1, 1, 0, 0, 0)
    $came = WaitFor { (BarHeight) -ge 20 } 500; Start-Sleep -Milliseconds 400; $stays = (BarHeight) -ge 20
    Check 'it comes when the mouse touches the edge, and stays while it is there' ($came -and $stays -and (Active) -eq $first)
    [void][W.U]::SetCursorPos($all.X + 700, $all.Y + 400); [W.U]::mouse_event(1, 1, 0, 0, 0)
    Check 'and hides when the mouse leaves' (WaitFor { (BarHeight) -le 4 } 800)
    Guard; Down $CTRL; Tap $SPACE; Up $CTRL; $came = WaitFor { (BarHeight) -ge 20 } 1000; Tap $ESC
    Check 'the leader key shows it, too' ($came -and (WaitFor { (BarHeight) -le 4 } 1000))
    function WorkBottom { [Windows.Forms.SystemInformation]::WorkingArea.Bottom }
    $end = WorkBottom; Reload "$base`ndock = on`ndock_place = bottom"
    Check 'it can be at the bottom, above the taskbar' (WaitFor { [void][W.U]::GetWindowRect((Bar), $r); (WorkBottom) -lt $end -and $r[1] -eq (WorkBottom) -and $r[3] -eq $end -and (WorkTop) -eq $before } 2000)
    # Windows rounds the place of the test window, which isn't scaled for the screen, by up to two pixels.
    # What others see of a window is smaller than its rectangle, which has an invisible border.
    function Fits { [void][W.U]::GetFrame($first, 9, $f, 16); $f[1] -ge (WorkTop) -and $f[3] -le (WorkBottom) + 2 }
    Leader 'wmz'; Start-Sleep -Milliseconds 100; Leader 'wH'; Start-Sleep -Milliseconds 400; $half = (Fits) -and $f[3] -eq (WorkBottom)
    Leader 'wn'; Start-Sleep -Milliseconds 400; $quarter = WaitFor { Fits } 1500
    Check "snapped windows end at the dock ($half, $quarter, $f, work $(WorkTop) $(WorkBottom))" ($half -and $quarter)
    $was = Place $first; Leader 'wS'; Start-Sleep -Milliseconds 60; Tap ([byte][char]'Q'); [void](WaitFor { Test-Path "$dir\config.windows" } 1500)
    Leader 'wc'; Start-Sleep -Milliseconds 400; $moved = (Place $first) -ne $was; Leader 'ww'; Start-Sleep -Milliseconds 60; Tap ([byte][char]'Q')
    $came = WaitFor { (Place $first) -eq $was } 3000
    Check "a saved layout comes back next to the dock ($was, moved $moved, now $(Place $first))" ($moved -and $came)
    Remove-Item "$dir\config.windows" -ErrorAction SilentlyContinue
    Reload "$base`ndock = on"; Check 'and moves to the top while it runs' (WaitFor { (WorkTop) -gt $before -and (WorkBottom) -eq $end } 2000); Reload $base
    Check 'turned off, it is gone and the strip is given back' ((WaitFor { (WorkTop) -eq $before } 2000) -and (Bar) -eq 0)
    $second.Kill(); [void]$second.WaitForExit(2000); $second = $null; FocusTarget
    #endregion
    #region tray
    # The menus of windows on the dock, and the icon of wJump next to the clock.
    function Shifted($vk) { Guard; Down $CTRL; Tap $SPACE; Up $CTRL; Start-Sleep -Milliseconds 80; Down $SHIFT; Tap $vk; Up $SHIFT; Start-Sleep -Milliseconds 150 }
    function Bar { [W.U]::FindWindow('wJumpDock', [NullString]::Value) }
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`ndock = on`ndock_left = tray, windows`ndock_middle =`ndock_right = clock`ndock_tray = Quokka icon"
    [void](WaitFor { $b = Bar; $b -ne 0 -and [W.U]::IsWindowVisible($b) } 2000); Start-Sleep -Milliseconds 800
    $r = [int[]]::new(4); [void][W.U]::GetWindowRect((Bar), $r)
    $hwnd = $first; FocusTarget
    Shifted 0x31; $open = OverlayVisible; Tap $ESC; Check 'Shift and a number open the menu of a window on the dock, Esc closes it' ($open -and (WaitFor { -not (OverlayVisible) } 1000) -and (Active) -eq $first)
    # On a window on the dock, right of the name of the icon that isn't there yet.
    $x = [int]($r[0] + 200 * $dpi / 96); [void][W.U]::SetCursorPos($x, ($r[1] + $r[3]) / 2); Start-Sleep -Milliseconds 100
    [W.U]::mouse_event(8, 0, 0, 0, 0); [W.U]::mouse_event(16, 0, 0, 0, 0)
    $open = WaitFor { OverlayVisible } 1500; Start-Sleep -Milliseconds 150
    $m = [int[]]::new(4); [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), $m); Tap $ESC; [void](WaitFor { -not (OverlayVisible) } 1000)
    Check "a right-click opens the menu next to the item (mouse $x, dock ends at $($r[3]), menu $m)" ($open -and [Math]::Abs($m[1] - $r[3]) -lt 60 -and $m[0] -le $x -and $m[2] -gt $x)
    FocusTarget
    Shifted 0x31; Tap 0x58; Check 'X maximizes it' (WaitFor { [W.U]::IsZoomed($first) } 1500)
    Shifted 0x31; Tap 0x58; Check 'and X again brings its size back' (WaitFor { -not [W.U]::IsZoomed($first) } 1500)
    # The first item is the icon of another test window. Its menu belongs to no window that was active before.
    $owner = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-File', "`"$here\target.ps1`"", '-Icon', '-Out', "`"$dir\icon.txt`"", '-Title', '"Quokka icon"'
    if (-not (WaitFor { (Lines "$dir\icon.txt") -like 'hwnd:*' } 15000)) { throw 'the window with an icon did not open' }
    Start-Sleep -Milliseconds 500; FocusTarget
    function Opened { @(Lines $log) -like 'shown Opened*' }
    function OnIcon($down, $up) {
        [void][W.U]::SetCursorPos($r[0] + 20, ($r[1] + $r[3]) / 2); Start-Sleep -Milliseconds 100
        [W.U]::mouse_event($down, 0, 0, 0, 0); [W.U]::mouse_event($up, 0, 0, 0, 0)
    }
    try {
        OnIcon 2 4; Check 'a click on an icon on the dock clicks the real one' (WaitFor { (Lines "$dir\icon.txt") -contains 'icon' } 3000)
        FocusTarget; $n = @(Opened).Count; OnIcon 8 16
        $hints = WaitFor { @(Opened).Count -gt $n } 4000; Start-Sleep -Milliseconds 200
        Check 'a right-click opens its menu, with hints' ($hints -and (OverlayVisible))
        if ($hints) { Tap 0x53; Check 'and a letter chooses from it' (WaitFor { @(Lines "$dir\icon.txt") -like 'context:*' } 1500) }
    } finally { Tap $ESC; [void]$owner.CloseMainWindow(); if (-not $owner.WaitForExit(3000)) { $owner.Kill() } }
    Start-Sleep -Milliseconds 300; $hwnd = $first; FocusTarget
    $n = ShownCount; Leader 'u'; Check 'leader, u shows all icons' (WaitFor { (ShownCount) -gt $n } 2500); Tap $ESC; Start-Sleep -Milliseconds 300
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"; FocusTarget
    #endregion
    #region status
    # What the dock says is not in the log, only which kind of thing was acted on.
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`ndock = on"
    function Acts($kind) { $n = @((Lines $log) -like "status *$kind*").Count; Leader 'I'; WaitFor { @((Lines $log) -like "status *$kind*").Count -gt $n } 1500 }
    $caps = { [Windows.Forms.Control]::IsKeyLocked('CapsLock') }; $was = & $caps
    if (-not $was) { Tap 0x14 }
    Check 'leader, I turns CapsLock off' ((Acts 'CapsLock') -and (WaitFor { -not (& $caps) } 1500))
    if ($was) { Tap 0x14 }
    if ($canCopy) {
        Set-Clipboard 'before'
        powershell.exe -NoProfile -ExecutionPolicy Bypass -File "$here\toast.ps1"
        Start-Sleep -Milliseconds 2500
        Check 'a login code that came is copied' ((Acts 'Code') -and (WaitFor { (Get-Clipboard -Raw) -eq '482913' } 1500))
        Check 'and is not in the log' (-not (Get-Content -Raw $log).Contains('482913'))
    }
    # A player without a sound. One of the user's that plays would come first, and must not be paused.
    $player = Start-Process powershell.exe -PassThru -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$here\player.ps1`"", "`"$dir\player.txt`""
    if (-not (WaitFor { (Lines "$dir\player.txt") -contains 'Playing' } 8000)) { 'SKIP  the player, as it did not start' }
    elseif ((Lines "$dir\player.txt") -contains 'others') { 'SKIP  the player, as another one plays' }
    else {
        Start-Sleep -Milliseconds 700
        $paused = (Acts 'Playing') -and (WaitFor { @(Lines "$dir\player.txt")[-1] -eq 'Paused' } 2000); Start-Sleep -Milliseconds 700
        Check 'what plays is paused, and goes on' ($paused -and (Acts 'Paused') -and (WaitFor { @(Lines "$dir\player.txt")[-1] -eq 'Playing' } 2000))
    }
    if (-not $player.HasExited) { $player.Kill() }
    #endregion
    #region today
    # Nothing here touches the player or notifications.
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"
    $todo = [IO.Path]::ChangeExtension($config, 'todo'); $day = Get-Date -Format 'yyyy-MM-dd'
    Leader 'E'; Check 'leader, E shows the panel for the day' (WaitFor { OverlayVisible } 1500); Start-Sleep -Milliseconds 200
    Tap ([byte][char]'N'); TypeText 'TEA'; Tap $ENTER
    Check 'N writes down something to do' (WaitFor { (Lines $todo) -contains "[ ] $day tea" } 1500)
    Tap ([byte][char]'1'); Check 'its number ticks it off, and the panel stays' ((WaitFor { (Lines $todo) -contains "[x] $day tea" } 1500) -and (OverlayVisible))
    Tap ([byte][char]'T'); TypeText '2S'; Tap $ENTER
    Check 'T takes how long a timer runs' (WaitFor { (Lines $log) -contains 'timer' } 1500)
    Check 'and it ends' (WaitFor { (Lines $log) -contains 'time is up' } 4000)
    Start-Sleep -Milliseconds 300; FocusTarget; Leader 'E'; [void](WaitFor { OverlayVisible } 1500); Tap $ESC
    Check 'Esc closes the panel' (WaitFor { -not (OverlayVisible) } 1000)
    if ($canCopy) {
        Set-Clipboard 'before'; Leader 'J'; [void](WaitFor { OverlayVisible } 1500); Start-Sleep -Milliseconds 500; Tap ([byte][char]'C'); Start-Sleep -Milliseconds 200
        Tap ([byte][char]'P'); [void](WaitFor { (Get-Clipboard -Raw) -ne 'before' } 1500); $color = Get-Clipboard -Raw
        # The message about it is at the edge of the window, not at the mouse.
        $at = [Windows.Forms.Cursor]::Position; $one = [Drawing.Bitmap]::new(1, 1); $g = [Drawing.Graphics]::FromImage($one); $g.CopyFromScreen($at, [Drawing.Point]::Empty, $one.Size)
        $pixel = $one.GetPixel(0, 0); $g.Dispose(); $one.Dispose()
        Check 'the control panel finds a color, and P copies it' ($color -eq ('#{0:X2}{1:X2}{2:X2}' -f $pixel.R, $pixel.G, $pixel.B))
    }
    #endregion
    #region timer
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`ndock = on`ndock_right = status, load, clock"
    LeaderPalette 'timer 2s'
    Check 'a timer that was typed in the palette starts' (WaitFor { (Lines $log) -contains 'timer' } 1500)
    Check 'and tells when it is done' (WaitFor { (Lines $log) -contains 'time is up' } 4000)
    Leader 'I'; Start-Sleep -Milliseconds 300; LeaderPalette 'timer 5'; Start-Sleep -Milliseconds 300; LeaderPalette 'timer'
    Check 'timer alone stops it' (WaitFor { (Lines $log) -contains 'timer stopped' } 1500)
    Start-Sleep -Milliseconds 1700
    Leader 'M'; Start-Sleep -Milliseconds 800
    Check 'leader, M shows what needs processor and memory' (OverlayVisible)
    Tap $ESC; Check 'and Esc closes it' (WaitFor { -not (OverlayVisible) } 1000)
    #endregion
    #region signs
    # Alone on the left, so their place is known.
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`ndock = on`ndock_left = volume`ndock_middle =`ndock_right = network, battery"
    $r = [int[]]::new(4); [void](WaitFor { $b = [W.U]::FindWindow('wJumpDock', [NullString]::Value); [void][W.U]::GetWindowRect($b, $r); $r[3] -gt $r[1] } 3000); Start-Sleep -Milliseconds 700
    [void][W.U]::SetCursorPos($r[0] + 14, ($r[1] + $r[3]) / 2); Start-Sleep -Milliseconds 100
    function Turn($by) { [W.U]::mouse_event(0x800, 0, 0, $by, [UIntPtr]::Zero); Start-Sleep -Milliseconds 400 }
    $before = Volume
    if ($null -eq $before) { 'SKIP  the wheel over the volume, as the sound is off' }
    else {
        $by = if ($before -ge 50) { -120 } else { 120 }
        Turn $by; $changed = Volume; Turn (-$by); $after = Volume
        if ($after -ne $before) { # an odd one: the keys for the volume go in steps of two
            Leader 'J'; [void](WaitFor { OverlayVisible } 1500)
            foreach ($i in 1..[Math]::Abs($after - $before)) { Down $SHIFT; Tap $(if ($after -lt $before) { 0x4C } else { 0x48 }); Up $SHIFT; Start-Sleep -Milliseconds 150 }
            Tap $ESC; [void](WaitFor { -not (OverlayVisible) } 1000)
        }
        Check "the wheel over the volume changes it ($before, $changed, $after, $(Volume))" ($changed -ne $before -and [Math]::Abs($after - $before) -le 1 -and (Volume) -eq $before)
    }
    [W.U]::mouse_event(2, 0, 0, 0, 0); [W.U]::mouse_event(4, 0, 0, 0, 0)
    Check 'a click opens the control panel' ((WaitFor { OverlayVisible } 1500) -and (Active) -eq $hwnd)
    # The window of wJump is larger by the shadow, the same on both sides.
    $p = [int[]]::new(4); Start-Sleep -Milliseconds 300; [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), $p)
    Check "next to the click ($p, dock $r)" ($p[0] -lt $r[0] + 60 -and [Math]::Min([Math]::Abs($p[3] - $r[1]), [Math]::Abs($p[1] - $r[3])) -lt 60)
    [W.U]::mouse_event(2, 0, 0, 0, 0); [W.U]::mouse_event(4, 0, 0, 0, 0)
    Start-Sleep -Milliseconds 700; Check 'and a second one closes it' (-not (OverlayVisible))
    Leader 'J'; [void](WaitFor { OverlayVisible } 1500); Start-Sleep -Milliseconds 300; [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), $p)
    Check "with keys it is in the middle ($p)" ([Math]::Abs(($p[0] + $p[2]) - ($r[0] + $r[2])) -lt 8); Tap $ESC; Start-Sleep -Milliseconds 200
    [W.U]::mouse_event(8, 0, 0, 0, 0); [W.U]::mouse_event(16, 0, 0, 0, 0)
    $open = WaitFor { (Active) -ne $hwnd } 3000; Start-Sleep -Milliseconds 900
    if ($open) { Tap $ESC }
    Check "a right-click opens the quick settings of Windows, and Esc leaves them" ($open -and (WaitFor { (Active) -eq $hwnd } 2000))
    #endregion
    #region controls
    # Only the volume, by one percent and back, and only if it is on: a change ends mute.
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"
    $before = Volume
    if ($null -eq $before) { 'SKIP  the control panel, as the sound is off' }
    else {
        $there, $back = if ($before -ge 50) { 'H', 'L' } else { 'L', 'H' }; $step = if ($before -ge 50) { -1 } else { 1 }
        Leader 'J'; $open = WaitFor { OverlayVisible } 1500
        Down $SHIFT; Tap ([byte][char]$there); Up $SHIFT; Start-Sleep -Milliseconds 200; $changed = Volume
        Down $SHIFT; Tap ([byte][char]$back); Up $SHIFT; Start-Sleep -Milliseconds 200; $after = Volume
        Check 'leader, J shows the control panel, and Shift+H and L change the volume' ($open -and $changed -eq $before + $step -and $after -eq $before)
        # The third row, below two with tiles. Its size goes by the width, which is 510 at 100%.
        $b = [int[]]::new(4); [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), $b); $k = ($b[2] - $b[0]) / 510
        $goal = $before + 10 * $step; $x = $b[0] + (10 + 4.9 * ($goal + 0.5)) * $k; $y = $b[1] + 157 * $k
        [void][W.U]::SetCursorPos($b[0] + (10 + 4.9 * ($before + 0.5)) * $k, $y); Start-Sleep -Milliseconds 150; [W.U]::mouse_event(2, 0, 0, 0, 0); Start-Sleep -Milliseconds 100
        [void][W.U]::SetCursorPos($x, $y); Start-Sleep -Milliseconds 100; [W.U]::mouse_event(4, 0, 0, 0, 0); Start-Sleep -Milliseconds 200; $dragged = Volume
        foreach ($i in 1..30) { $now = Volume; if ($now -eq $before) { break }; Down $SHIFT; Tap ([byte][char]$(if ($now -gt $before) { 'H' } else { 'L' })); Up $SHIFT; Start-Sleep -Milliseconds 120 }
        Check "the mouse drags a slider, and the panel stays" ([Math]::Abs($dragged - $goal) -le 1 -and (OverlayVisible) -and (Volume) -eq $before)
        Tap $ESC; Check 'Esc closes it' (WaitFor { -not (OverlayVisible) } 1000)
    }
    # Power mode and quiet, and back. Read by another wJump, so it is what Windows says.
    function Modes {
        $all = @(& $Exe --controls | ForEach-Object { $_ }) -join "`n"
        $power = [regex]::Match($all, '\tPower\t.*Choice\((\d)').Groups[1].Value
        $quiet = [regex]::Match($all, '\tQuiet\t.*Switch\((\w+)').Groups[1].Value
        "$power $quiet"
    }
    $before = Modes
    if ($before -notmatch '^\d (true|false)$') { "SKIP  power mode and quiet, as this Windows doesn't have both" }
    else {
        FocusTarget; Leader 'J'; [void](WaitFor { OverlayVisible } 1500); Start-Sleep -Milliseconds 400
        Tap ([byte][char]'R'); Tap ([byte][char]'R'); Tap ([byte][char]'Q'); Tap ([byte][char]'Q'); Start-Sleep -Milliseconds 300; $changed = Modes
        Tap ([byte][char]'Q'); Tap ([byte][char]'R'); foreach ($i in 1..2) { Tap ([byte][char]'R') }; Start-Sleep -Milliseconds 300; $after = Modes
        $p, $q = $before -split ' '; $other = "$(([int]$p + 1) % 3) $(if ($q -eq 'true') { 'false' } else { 'true' })"
        Check 'letters change power mode and quiet, and back' ($changed -eq $other -and $after -eq $before)
        if ($after -ne $before) { "power mode and quiet were '$before' and are now '$after': please set them back" }
        Tap $ESC
    }
    #endregion
    #region extensions
    # A list with input that was typed, a line that runs the extension again, and one that shows nothing, by its key.
    function Extension($id, $ini, $script) {
        $folder = "$dir\extensions\$id"; [void](New-Item -ItemType Directory -Force $folder)
        [IO.File]::WriteAllText("$folder\extension.ini", $ini); [IO.File]::WriteAllText("$folder\go.cmd", $script)
        # As the settings do it: length and contents of each name and file.
        $all = [IO.MemoryStream]::new()
        foreach ($name in 'extension.ini', 'go.cmd') { foreach ($part in [Text.Encoding]::UTF8.GetBytes($name), [IO.File]::ReadAllBytes("$folder\$name")) { $all.Write([BitConverter]::GetBytes([uint64]$part.Length)); $all.Write($part) } }
        Add-Content "$dir\config.allowed" "$([Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($all.ToArray())).ToLower()) $id"
    }
    $ran = "$dir\ran.txt"
    Extension 'quokkas' "name = Quokka list`nword = quokka`nshows = list`ncommand = go.cmd" "@if %WJUMP%==run (findstr `"^`" >`"$ran`") else (echo Alpha& echo Beta`tdetail`trun first 1`trun second 2)"
    Extension 'silent' "name = Silent quokka`ncommand = go.cmd`nbar = go.cmd" "@if %WJUMP%==bar (echo quokka`tred) else (echo started>>`"$ran`")"
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`ndock = on`nlaunch_hotkey = ctrl+shift+space`nsequence = x | Silent | run `"silent`""
    function Launch { Guard; $n = ShownCount; Down $CTRL; Down $SHIFT; Tap $SPACE; Up $SHIFT; Up $CTRL; WaitShown $n }
    function Extensions { @((Lines $log) -eq 'extension').Count }
    function Ran($text) { WaitFor { "$(Lines $ran)" -like $text } 3000 }
    Start-Sleep -Milliseconds 300; FocusTarget
    Launch; $n = Extensions; TypeText 'quokka'; Tap $SPACE; TypeText 'beta'; Tap $ENTER
    $open = WaitFor { (Extensions) -gt $n } 1500; Start-Sleep -Milliseconds 700
    Check 'the word of an extension opens its list' ($open -and (OverlayVisible) -and (Active) -eq $first)
    Tap $ENTER; Check 'what was typed after the word chose the line, and Enter runs it' (Ran 'first 1*')
    Launch; TypeText 'quokka'; Tap $ENTER; Start-Sleep -Milliseconds 700; TypeText 'beta'; Down $SHIFT; Tap $ENTER; Up $SHIFT
    Check 'Shift+Enter runs the second action' (Ran 'second 2*')
    Remove-Item $ran; Start-Sleep -Milliseconds 300; FocusTarget; Leader 'x'; Check 'a key after the leader key starts one' (Ran 'started*')
    Add-Content "$dir\extensions\silent\go.cmd" "`r`n"; Remove-Item $ran; Leader 'x'
    Check 'one that was changed does not start, and says so' ((WaitFor { OverlayVisible } 1500) -and -not (Test-Path $ran))
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"; Start-Sleep -Milliseconds 300; FocusTarget
    #endregion
    #region taskbar
    function Taskbar { [W.U]::IsWindowVisible([W.U]::FindWindow('Shell_TrayWnd', [NullString]::Value)) }
    $base = "taskbar = false`nother_windows = false`nocr_when_empty = false"; $had = Taskbar
    try {
        Reload "$base`nhide_taskbar = on"
        Check 'the taskbar can be hidden' ((WaitFor { -not (Taskbar) } 2000) -and (Active) -eq $first)
        $screen = [Windows.Forms.Screen]::PrimaryScreen
        Check 'its strip of the screen is free' (WaitFor { [Windows.Forms.SystemInformation]::WorkingArea.Bottom -eq $screen.Bounds.Bottom } 2000)
        $bar = [W.U]::FindWindow('Shell_TrayWnd', [NullString]::Value)
        [void][W.U]::ShowWindowAsync($bar, 8); Start-Sleep -Milliseconds 300
        Check 'if Windows shows it again, it goes at once, and could not be seen' (-not (Taskbar) -and ([W.U]::GetStyle($bar, -20) -band 0x80000))
        $n = ShownCount; Leader 'u'; $icons = $false; $moved = $false
        foreach ($i in 1..150) { if ([Windows.Forms.SystemInformation]::WorkingArea.Bottom -ne $screen.Bounds.Bottom) { $moved = $true }; if ((ShownCount) -gt $n) { $icons = $true; break }; Start-Sleep -Milliseconds 20 }
        Check 'its hidden icons still get hints' $icons
        Check 'and no window makes room for it' (-not $moved)
        $b = [int[]]::new(4); [void][W.U]::GetWindowRect($bar, $b); $x = $b[2] - 150 * $dpi / 96
        Check "a click there reaches it, at $($b[1]) to $($b[3])" ([W.U]::GetAncestor([W.U]::WindowFromPoint([int]$x, [int](($b[1] + $b[3]) / 2)), 2) -eq $bar)
        Tap $ESC; Start-Sleep -Milliseconds 600; Check 'Esc gives the focus back' ((Active) -eq $first)
        FocusTarget; Check 'after that it is hidden again' (WaitFor { -not (Taskbar) } 2000)
        Leader 'T'; $there = WaitFor { Taskbar } 2000; Tap 0x5B; Start-Sleep -Milliseconds 700; Tap $ESC; Start-Sleep -Milliseconds 400; FocusTarget; Start-Sleep -Milliseconds 300
        Check 'leader, T shows it, also when another window becomes active' ($there -and (Taskbar))
        Leader 'T'; Check 'and hides it again' (WaitFor { -not (Taskbar) } 2000)
        # An icon on the dock, with the taskbar hidden.
        $owner = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList '-NoProfile', '-File', "`"$here\target.ps1`"", '-Icon', '-Out', "`"$dir\icon2.txt`"", '-Title', '"Quokka icon"'
        try {
            if (-not (WaitFor { (Lines "$dir\icon2.txt") -like 'hwnd:*' } 15000)) { throw 'the window with an icon did not open' }
            Reload "$base`nhide_taskbar = on`ndock = on`ndock_left = tray, windows`ndock_middle =`ndock_right = clock`ndock_tray = Quokka icon"
            Start-Sleep -Milliseconds 1200; FocusTarget
            $d = [int[]]::new(4); [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpDock', [NullString]::Value), $d)
            [void][W.U]::SetCursorPos($d[0] + 20, ($d[1] + $d[3]) / 2); Start-Sleep -Milliseconds 100; [W.U]::mouse_event(2, 0, 0, 0, 0); [W.U]::mouse_event(4, 0, 0, 0, 0)
            $e = [int[]]::new(4); $still = $true; $seen = $false
            foreach ($i in 1..100) { [void][W.U]::GetWindowRect([W.U]::FindWindow('wJumpDock', [NullString]::Value), $e); if ("$e" -ne "$d") { $still = $false }
                if ((Taskbar) -and -not ([W.U]::GetStyle($bar, -20) -band 0x80000)) { $seen = $true }; Start-Sleep -Milliseconds 20 }
            Check 'a click on an icon on the dock still clicks the real one' ((Lines "$dir\icon2.txt") -contains 'icon')
            Check 'without the taskbar being seen, and the dock stays in its place' ($still -and -not $seen)
            Check 'and it is hidden after that' (WaitFor { -not (Taskbar) } 2500)
            $list = [W.U]::FindWindow('TopLevelWindowForOverflowXamlIsland', [NullString]::Value)
            Check 'the list of icons is closed, and the window has the focus again' (-not [W.U]::IsWindowVisible($list) -and (Active) -eq $first)
            $n = @((Lines "$dir\icon2.txt") -eq 'icon').Count
            [void][W.U]::SetCursorPos($d[0] + 20, ($d[1] + $d[3]) / 2); Start-Sleep -Milliseconds 100; [W.U]::mouse_event(2, 0, 0, 0, 0); [W.U]::mouse_event(4, 0, 0, 0, 0)
            Check 'a second click arrives too' (WaitFor { @((Lines "$dir\icon2.txt") -eq 'icon').Count -eq $n + 1 } 3000)
            [void](WaitFor { -not (Taskbar) } 3500)
        } finally { [void]$owner.CloseMainWindow(); if (-not $owner.WaitForExit(3000)) { $owner.Kill() } }
    } finally { Reload $base }
    Check 'and it comes back' ((WaitFor { (Taskbar) -eq $had } 2000) -and -not (Test-Path "$dir\config.taskbar") -and -not ([W.U]::GetStyle([W.U]::FindWindow('Shell_TrayWnd', [NullString]::Value), -20) -band 0x80000))
    #endregion
    #region desktops
    # Only between desktops that are there already, and back to the one it started on.
    if ($ids.Count -ge 32) {
        $start = Current; $last = [guid]::new([byte[]]$ids[-16..-1]).ToString()
        $go, $return = if ($start -eq $last) { 'h', 'l' } else { 'l', 'h' }
        Leader "d$($go.ToUpper())"
        Check "leader, d takes the window to another desktop ($go)" (WaitFor { (Current) -ne $start -and (Active) -eq $first } 2500)
        Leader "d$($return.ToUpper())"
        Check 'and brings it back' (WaitFor { (Current) -eq $start -and (Active) -eq $first } 2500)
        $number = 1 + [Array]::IndexOf(@(0..($ids.Count / 16 - 1) | ForEach-Object { [guid]::new([byte[]]$ids[($_ * 16)..($_ * 16 + 15)]).ToString() }), $start)
        $beside = $number + $(if ($go -eq 'l') { 1 } else { -1 }); Leader "ds$beside"
        $sent = WaitFor { Cloaked $first } 2500; Start-Sleep -Milliseconds 600
        Check "leader, d, s sends the window there, and the user stays ($number to $beside, sent $sent, stayed $((Current) -eq $start), active $((Active) -eq $first))" ($sent -and (Current) -eq $start -and (Active) -ne $first)
        $hwnd = Active; Leader "d$go"; [void](WaitFor { (Current) -ne $start } 2500); Start-Sleep -Milliseconds 500
        $hwnd = $first; FocusTarget; Leader "d$($return.ToUpper())"
        [void](WaitFor { (Current) -eq $start -and (Active) -eq $first } 2500); Start-Sleep -Milliseconds 300
        Leader "d$go"
        $away = WaitFor { (Current) -ne $start } 2500; Start-Sleep -Milliseconds 500
        $hwnd = Active; Leader "d$return"
        Check 'leader, d goes to another desktop and back' ($away -and (WaitFor { (Current) -eq $start } 2500))
        Start-Sleep -Milliseconds 500; $hwnd = $first; FocusTarget
        Reload "taskbar = false`nother_windows = false`ndesktop_keys = ctrl+alt"
        Guard; Down $CTRL; Down $ALT; Tap ([byte][char]$there); Up $ALT; Up $CTRL; $away = WaitFor { (Current) -ne $start } 2500; Start-Sleep -Milliseconds 500
        $number = 1 + [Array]::IndexOf(@(0..($ids.Count / 16 - 1) | ForEach-Object { [guid]::new([byte[]]$ids[($_ * 16)..($_ * 16 + 15)]).ToString() }), $start)
        $hwnd = Active; Guard; Down $CTRL; Down $ALT; Tap ([byte][char]"$number"); Up $ALT; Up $CTRL
        Check 'a shortcut goes straight to a desktop' ($away -and (WaitFor { (Current) -eq $start } 2500))
        Start-Sleep -Milliseconds 500; $hwnd = $first; FocusTarget
        # Another window is sent there alone.
        OpenThird
        Leader 'b'; Start-Sleep -Milliseconds 100; Tap ([byte][char]$there); Tap ([byte][char]'X')
        $gone = WaitFor { Cloaked $wombat } 1500; if (OverlayVisible) { Tap $ESC }
        Check 'a number and a letter in the switcher send a window to that desktop' ($gone -and (Current) -eq $start -and (WaitFor { (Active) -eq $first } 1000))
        $third.Kill(); Start-Sleep -Milliseconds 200; FocusTarget
    } else { 'SKIP  desktops, because there is only one' }
    # A new one comes last and is closed again, so the user's are as before.
    function Ids { @([byte[]](Get-ItemProperty $vd -ErrorAction SilentlyContinue).VirtualDesktopIDs).Count / 16 }
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"
    $start = Current; $many = Ids; Leader 'dn'
    $made = WaitFor { (Current) -ne $start -and (Ids) -gt $many } 2500; Check 'leader, d, n makes a new desktop and goes there' $made
    if ($made) {
        $new = Current; Start-Sleep -Milliseconds 700
        $hwnd = Active; LeaderPalette 'test target'; $hwnd = $first
        Check 'the palette finds a window on another desktop, and goes there' (WaitFor { (Current) -eq $start -and (Active) -eq $first } 2500)
        Start-Sleep -Milliseconds 500; foreach ($i in 1..10) { if ((Current) -eq $new) { break }; $hwnd = Active; Leader 'dl'; Start-Sleep -Milliseconds 700 }
        # Only ever the new one.
        if ((Current) -eq $new) { $hwnd = Active; Leader 'dx'; [void](WaitFor { (Ids) -eq $many } 2500) }
        Check 'leader, d, x closes it' ((Ids) -eq $many)
        foreach ($i in 1..10) { if ((Current) -eq $start) { break }; $hwnd = Active; Leader 'dh'; Start-Sleep -Milliseconds 700 }
        $hwnd = $first; FocusTarget
    }
    #endregion
    #region off
    Reload "taskbar = false`noff_in = pwsh.exe"
    $n = ShownCount; Guard; Down $CTRL; Tap $SEMI; Up $CTRL; Start-Sleep -Milliseconds 500
    Check 'no hints in an app where wJump is off' ((ShownCount) -eq $n)
    Reload "taskbar = false"
    Hints; Tap $ESC
    Check 'and hints again when it is allowed' ((ShownCount) -eq $n + 1)
    #endregion
    #region recording
    # Its result opens the settings window, and one of the user must not get it.
    if ([W.U]::FindWindow('wJumpSettings', [NullString]::Value) -ne 0) { throw 'Close the settings window of wJump first' }
    $recorded = [IO.Path]::ChangeExtension($config, 'recorded')
    # Reads the steps before the settings window takes them, and closes that one.
    function StopRecording {
        Leader 'Q'
        $found = WaitFor { Test-Path $recorded } 3000
        $text = if ($found) { @(Lines $recorded) } else { @('', '') }
        $taken = WaitFor { -not (Test-Path $recorded) } 15000
        Get-CimInstance Win32_Process -Filter "ParentProcessId=$($app.Id)" | Where-Object CommandLine -like '*--settings*' | ForEach-Object { Stop-Process -Id $_.ProcessId }
        [void](WaitFor { [W.U]::FindWindow('wJumpSettings', [NullString]::Value) -eq 0 }); FocusTarget
        $text; $taken
    }
    NewTarget '-Secret'
    $alpha = LabelOf 'Alpha'; $row = & $Exe --config $config --dump $hwnd | ForEach-Object { , ($_ -split "`t") } | Where-Object { $_[1] -eq 'Two' }
    $two = [int[]]([regex]::Matches($row[3], '\d+').Value)
    function Record { Leader 'Q'; [void](WaitFor { @(Lines $log)[-1] -eq 'recording' }); Start-Sleep -Milliseconds 100; Guard }
    Record; LeaderHints 'i'; Start-Sleep -Milliseconds 400; Guard; TypeText 'secret'; Start-Sleep -Milliseconds 200
    $left, $steps, $taken = StopRecording
    Check 'a password is not recorded' ((LastText) -like '*secret' -and $left -eq 'a password' -and $steps -eq 'click "Editor"')
    Check 'the settings window takes the recorded steps' $taken

    NewTarget
    Record; Hints; TypeLabel $alpha; Start-Sleep -Milliseconds 300
    LeaderHints 'i'; Start-Sleep -Milliseconds 400; Guard; TypeText 'hi yo'; Down $CTRL; Tap ([byte][char]'A'); Up $CTRL; TypeText 'k'
    [void][W.U]::SetCursorPos(($two[0] + $two[2]) / 2, ($two[1] + $two[3]) / 2); Start-Sleep -Milliseconds 50
    foreach ($i in 1, 2) { [W.U]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); [W.U]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60 }
    Start-Sleep -Milliseconds 200; $left, $steps, $taken = StopRecording
    Check 'hints, typing, keys and the mouse are recorded' ($steps -eq 'click "Alpha" click "Editor" wait 300 type "hi yo" ctrl+a type "k" double-click "Two"' -and $left -eq '')
    if ($steps -notlike '*double*') { "      $steps / $left" }
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false`nsequence = z | Again | $steps"
    $n = Count 'click:Alpha'; $d = Count 'double:Two'; Leader 'z'
    Check 'and can be played' ((WaitFor { (Count 'double:Two') -eq $d + 1 } 5000) -and (Count 'click:Alpha') -eq $n + 1 -and (LastText) -eq 'text:k')
    Reload "taskbar = false`nother_windows = false`nocr_when_empty = false"
    #endregion
    #region reading
    Reload "taskbar = false`nocr_when_empty = false"
    NewTarget '-Empty'
    Down $CTRL; Tap $SEMI; Up $CTRL
    Check 'a window with nothing to click shows a message' ((WaitFor { (Lines $log) -like 'no hints: Nothing*' }) -and (WaitFor { OverlayVisible } 500))
    Check 'the message goes away by itself' (WaitFor { -not (OverlayVisible) } 2500)

    Reload "taskbar = false`nocr_when_empty = true"
    NewTarget '-Painted'; Start-Sleep -Milliseconds 300
    Hints; Tap $SLASH; TypeText 'painted'; Tap $ENTER
    Check 'text without accessibility data can be found and clicked' (Saw 'painted:True')
    $n = ShownCount; Hints; Tap $SPACE; WaitShown ($n + 1)
    Check 'Space reads the text on demand' ((@(Lines $log) -like 'shown*')[-1] -like 'shown Text elements=1*')
    Tap $ESC
    # In the middle of the screen, where the window is. Only whether its text is there gets looked at.
    if ($canCopy) {
        foreach ($keys in 'YS', 'YS  ') {
            Set-Clipboard 'before'; Start-Sleep -Milliseconds 200; Leader $keys.Trim(); Start-Sleep -Milliseconds 100
            if ($keys -like '* ') { Tap $SPACE; Tap $SPACE } else { Tap $ENTER }
            Check "leader, Y copies the text of a part of the screen$(if ($keys -like '* ') { ', also from one place to another' })" (WaitFor { "$(Get-Clipboard -Raw)" -like '*Painted words*' } 3000)
            Start-Sleep -Milliseconds 300
        }
    }
    #endregion
    #region copied
    if (-not $canCopy) { 'SKIP  clipboard history: the clipboard has something that could not be put back' } else {
        $base = "taskbar = false`nother_windows = false`nocr_when_empty = false"; $kept = "$dir\config.clipboard"
        Reload "$base`nclipboard_history = on`nsnippet = Greeting | Kind regards"
        Set-Clipboard 'first one'; Start-Sleep -Milliseconds 300
        $data = [Windows.Forms.DataObject]::new(); $data.SetText('top secret')
        $data.SetData('ExcludeClipboardContentFromMonitorProcessing', [IO.MemoryStream]::new([byte[]](1, 0, 0, 0)))
        [Windows.Forms.Clipboard]::SetDataObject($data, $true); Start-Sleep -Milliseconds 300
        Set-Clipboard 'second one'; Start-Sleep -Milliseconds 300
        function Field { LeaderHints 'i'; Start-Sleep -Milliseconds 100; Down $CTRL; Tap ([byte][char]'A'); Up $CTRL }
        Field; Leader 'V'; Start-Sleep -Milliseconds 250; Tap 0x28; Tap $ENTER
        Check 'what was copied before is pasted, without the one marked as private' (WaitFor { (LastText) -eq 'text:first one' } 2000)
        Field; Leader 'V'; Start-Sleep -Milliseconds 250; TypeText 'secret'; Start-Sleep -Milliseconds 100; Tap $ENTER; Start-Sleep -Milliseconds 400; Tap $ESC
        Check 'and the private one is not found' ((LastText) -ne 'text:top secret')
        Field; Leader 'V'; Start-Sleep -Milliseconds 250; TypeText 'greet'; Tap $ENTER
        Check 'a snippet is pasted by its name' (WaitFor { (LastText) -eq 'text:Kind regards' } 2000)
        Check 'the file is there and nothing in it can be read' ((WaitFor { Test-Path $kept } 6000) -and -not ([Text.Encoding]::UTF8.GetString([IO.File]::ReadAllBytes($kept)) -match 'first|second'))
        LeaderPalette 'forget everything'
        Check 'one command forgets all' (WaitFor { -not (Test-Path $kept) } 2000)
        Set-Clipboard 'third one'; [void](WaitFor { Test-Path $kept } 6000); Reload $base
        Check 'turned off, nothing stays' (WaitFor { -not (Test-Path $kept) } 3000)
    }
    #endregion
    #region areas
    NewTarget '-TwoAreas'; Start-Sleep -Milliseconds 300
    Hints -Scroll; Tap ([byte][char]'S'); Start-Sleep -Milliseconds 60; Tap ([byte][char]'J')
    $one = WaitFor { (Lines $events) -like '*:-1' } 1500
    Tap $TAB; Start-Sleep -Milliseconds 60; Tap ([byte][char]'J')
    Check 'Tab goes on in the other scroll area' ($one -and (WaitFor { @((Lines $events) -like '*:-1' | Select-Object -Unique).Count -eq 2 } 1500))
    foreach ($i in '1', '2') { Tap ([byte][char]$i); Start-Sleep -Milliseconds 60; Tap ([byte][char]'K') }
    Check 'and a number goes to its area' (WaitFor { @((Lines $events) -like '*:1' | Select-Object -Unique).Count -eq 2 } 1500)
    # Shift is sent up before the wheel turns, but the user still holds it.
    $count = { param($end) @((Lines $events) -like "*:$end").Count }
    $down = & $count '-1'; $up = & $count '1'
    Down $SHIFT; Tap ([byte][char]'J'); [void](WaitFor { (& $count '-1') -gt $down } 1500); $down = (& $count '-1') + 5; Tap ([byte][char]'G')
    [void](WaitFor { (& $count '-1') -gt $down -or (& $count '1') -gt $up } 2000)
    Check 'Shift still counts after scrolling with it' ((& $count '-1') -gt $down -and (& $count '1') -eq $up)
    Up $SHIFT; Tap $ESC
    #endregion
    #region words
    if ($canCopy) {
        NewTarget '-Words'; Start-Sleep -Milliseconds 300; Set-Clipboard 'before'
        LeaderHints 'v'; Tap ([byte][char]'A'); Start-Sleep -Milliseconds 50; Tap ([byte][char]'D')
        Check 'leader, v selects from word to word and copies' (WaitFor { "$(Get-Clipboard -Raw)".Trim() -eq 'second third' } 2500)

        # One letter at a time: each is seen by wJump before the next is sent.
        function Slowly($text) { foreach ($c in $text.ToCharArray()) { TypeText "$c"; Start-Sleep -Milliseconds 60 } }
        NewTarget '-Words'; Start-Sleep -Milliseconds 300
        LeaderHints 'a'; Slowly 'D'; Start-Sleep -Milliseconds 100; Guard; TypeText 'x'
        Check 'leader, a puts the cursor before a word' (WaitFor { (LastText) -eq 'text:first second xthird fourth' } 1500)
        NewTarget '-Words'; Start-Sleep -Milliseconds 300
        LeaderHints 'a'; Down $SHIFT; Tap ([byte][char]'A'); Start-Sleep -Milliseconds 40; Up $SHIFT; Start-Sleep -Milliseconds 100; Guard; TypeText 'x'
        Check 'and with Shift behind it' (WaitFor { (LastText) -eq 'text:first secondx third fourth' } 1500)
        NewTarget '-Words'; Start-Sleep -Milliseconds 300; Set-Clipboard 'before'
        LeaderHints 'e'; Slowly 'AD'; Start-Sleep -Milliseconds 600; Guard; TypeText 'x'
        Check 'leader, e selects text to type over it' ((WaitFor { (LastText) -eq 'text:first x fourth' } 1500) -and (Get-Clipboard -Raw) -eq 'before')
        # What can be selected would be sent to Google, so this is only tried where nothing can.
        NewTarget '-Painted'; Start-Sleep -Milliseconds 300
        LeaderHints 'q'; Tap $ENTER
        Check 'leader, q says so when text can not be selected' (WaitFor { (Lines $log) -contains 'selected text: nothing done' } 3000)

        NewTarget '-Page'; Start-Sleep -Milliseconds 300
        function Copied($text) { WaitFor { ("$(Get-Clipboard -Raw)".Trim() -replace '\s+', ' ') -eq $text } 2500 }
        LeaderHints 'v'; TypeText 'A'; Start-Sleep -Milliseconds 60; Tap $ENTER
        Check 'a line and Enter copy the whole line' (Copied 'eagle frost green house')
        LeaderHints 'v'; TypeText 'A'; Start-Sleep -Milliseconds 60; Down $SHIFT; Tap $ENTER; Start-Sleep -Milliseconds 40; Up $SHIFT
        Check 'Shift+Enter copies the paragraph' (Copied 'Alpha brown clock delta eagle frost green house')
        $n = @(Lines $log | Where-Object { $_ -eq 'scrolled' }).Count
        LeaderHints 'v'; [W.U]::mouse_event(0x800, 0, 0, -120, [UIntPtr]::Zero)
        Check 'the wheel closes hints that no longer fit' ((WaitFor { @(Lines $log | Where-Object { $_ -eq 'scrolled' }).Count -gt $n } 1500) -and -not (OverlayVisible))
        Reload "taskbar = false`nocr_when_empty = false`nselect_by = letters"
        LeaderHints 'v'; TypeText 'cl'; Start-Sleep -Milliseconds 60; TypeText 'fr'
        Check 'words are found by their first two letters' (Copied 'clock delta eagle frost')
        Reload "taskbar = false`nocr_when_empty = false`nselect_by = word"
        NewTarget '-Page'; Start-Sleep -Milliseconds 300 # selected text can be misread
        LeaderHints 'v'; TypeText 'A'; Start-Sleep -Milliseconds 60; TypeText 'F'
        Check 'and with a hint for every word' (Copied 'brown clock delta')
    }
    #endregion
    #region tutor
    # The tutor: training with the real keys while wJump is paused, and lessons with wJump at work.
    $learned = "$dir\config.training"
    Reload "taskbar = false`nocr_when_empty = false`nselect_by = letters"
    LeaderPalette 'practise'
    Check 'the palette opens the tutor' (WaitFor { $script:tutor = [W.U]::FindWindow('wJumpTutor', [NullString]::Value); $tutor -ne 0 -and (Active) -eq $tutor } 15000)
    $hwnd = $tutor
    $target.Kill() # it stays on top, and would get the clicks
    function ClickIn($name) { $l = LabelOf $name; Hints; TypeLabel $l; Start-Sleep -Milliseconds 300 }
    Leader 'wK'; Start-Sleep -Milliseconds 700 # everything on the page is in view then
    ClickIn 'Train Hotkeys'
    $n = ShownCount
    foreach ($vk in $SEMI, $SPACE, 0xDE, $SEMI) { Guard; Down $CTRL; Tap $vk; Up $CTRL; Start-Sleep -Milliseconds 250 }
    Check 'training takes the keys, and wJump does not act on them' ((WaitFor { (Lines $learned) -like 'card hotkey 1 *' }) -and (ShownCount) -eq $n)
    Tap $ESC; Start-Sleep -Milliseconds 400
    ClickIn 'Start: Click with hints'; ClickIn 'Click me'
    Check 'afterwards wJump works again, and a lesson goes on' ([bool](LabelOf 'Report'))
    ClickIn 'Leave'
    function StepDone { Start-Sleep -Milliseconds 1300 }
    & {
        ClickIn 'Start: Work with text'
        LeaderHints 'i'; TypeText 'A'; Start-Sleep -Milliseconds 150; TypeText 'x'; StepDone
        if ($canCopy) { LeaderHints 'v'; TypeText 'gr'; Start-Sleep -Milliseconds 60; TypeText 'pe'; Start-Sleep -Milliseconds 600; StepDone } else { ClickIn 'Skip this step' }
        LeaderHints 'a'; TypeText 'do'; StepDone
        LeaderHints 'e'; TypeText 'fr'; Start-Sleep -Milliseconds 60; TypeText 'fr'; Start-Sleep -Milliseconds 600; Guard; TypeText 'monday'
        Check "the text lesson sees fields, the cursor and replacing$(if ($canCopy) { ', and copying' })" (WaitFor { (Lines $learned) -contains 'lesson text' })
        StepDone
    }
    ClickIn 'Start: Scroll, grid and mouse'
    Leader 's'; Start-Sleep -Milliseconds 400; Down $SHIFT; Tap ([byte][char]'G'); Start-Sleep -Milliseconds 40; Up $SHIFT; Start-Sleep -Milliseconds 100; Tap $ESC
    Check 'Esc works right after Shift+G' (WaitFor { -not (OverlayVisible) } 1000)
    StepDone
    ClickIn 'Skip this step'; ClickIn 'Skip this step'
    Check 'the scroll lesson sees scrolling' (WaitFor { (Lines $learned) -contains 'lesson scroll' })
    Start-Sleep -Milliseconds 300
    ClickIn 'Start: Move and switch windows'
    Leader 'wH'; StepDone; LeaderPalette 'right half'; StepDone; Leader 'wK'; StepDone
    ClickIn 'Skip this step'
    Check 'the window lesson sees where the window goes' (WaitFor { (Lines $learned) -contains 'lesson windows' })
    Start-Sleep -Milliseconds 300
    & {
        ClickIn 'Start: More with items'
        function Paste { Leader 'i'; Start-Sleep -Milliseconds 500; Guard; Down $CTRL; Tap ([byte][char]'V'); Up $CTRL; StepDone }
        function On($keys, $name) { $l = LabelOf $name; LeaderHints $keys; TypeLabel $l; Start-Sleep -Milliseconds 300 }
        On 'k' 'Daily report'; Tap ([byte][char]'7'); Start-Sleep -Milliseconds 400
        Check 'an item of the lesson gets a key of its own' ((LabelOf 'Daily report') -eq '7')
        Hints; TypeLabel '7'; StepDone
        if ($canCopy) {
            On 'y' 'Order 4711'; Paste
            LeaderHints 'l'; TypeText 'S'; Start-Sleep -Milliseconds 300; Paste
        } else { ClickIn 'Skip this step'; ClickIn 'Skip this step' }
        On 'c' 'News'; StepDone
        $n = ShownCount; On 'h' 'Photo'; [void](WaitFor { (ShownCount) -gt $n + 1 } 2000); Tap ([byte][char]'S'); StepDone
        ClickIn 'Skip this step' # reading the screen: its letters are not known here
        ClickIn 'Skip this step' # nor is the place of the picture
        Leader 'jj'; Start-Sleep -Milliseconds 150; Tap ([byte][char]'K'); Start-Sleep -Milliseconds 150; Tap $ESC; StepDone
        Check "the item lesson sees keys, middle-clicks and the mouse, the volume$(if ($canCopy) { ', and copying' })" (WaitFor { (Lines $learned) -contains 'lesson items' })
        Start-Sleep -Milliseconds 300
    }
    ClickIn 'Start: More with windows'
    Leader 'wy'; StepDone
    Leader 'wr'; Start-Sleep -Milliseconds 100; Tap ([byte][char]'L'); Start-Sleep -Milliseconds 100; Down $SHIFT; Tap ([byte][char]'L'); Start-Sleep -Milliseconds 40; Up $SHIFT; Start-Sleep -Milliseconds 100; Tap $ESC; StepDone
    ClickIn 'Skip this step' # needs another window
    Leader 'wST'; Start-Sleep -Milliseconds 400; Leader 'wL'; Start-Sleep -Milliseconds 400; Leader 'ww'; TypeText 'T'
    Check 'the other window lesson sees quarters, steps and layouts' (WaitFor { (Lines $learned) -contains 'lesson arrange' } 5000)
    Check 'and its layout is removed again' (WaitFor { (Test-Path "$dir\config.windows") -and -not ((Lines "$dir\config.windows") -contains '[T]') })
    Start-Sleep -Milliseconds 300
    & {
        Leader 'wK'; Start-Sleep -Milliseconds 500
        ClickIn 'Start: Two windows'
        # Gives the window to practise with a letter that surely is its own.
        function Mark {
            if (-not (WaitFor { $script:practice = [W.U]::FindWindow('wJumpPractice', [NullString]::Value); $practice -ne 0 } 3000)) { throw 'no window to practise with' }
            $hwnd = $practice; FocusTarget; Leader 'wmX'; Start-Sleep -Milliseconds 100; $hwnd = $tutor; FocusTarget; Leader "'x"
            if (-not (WaitFor { (Active) -eq $practice } 1500)) { throw 'the letter is not of our window' }
            $hwnd = $tutor; FocusTarget; Start-Sleep -Milliseconds 200
        }
        Mark; Leader 'wvx'; StepDone
        Mark; $l = LabelOf 'Box'; LeaderHints 'D'; TypeLabel $l; Start-Sleep -Milliseconds 100; Tap ([byte][char]'X')
        if (WaitFor { (Active) -eq $practice } 2000) { Start-Sleep -Milliseconds 300; Tap $SPACE }
        Start-Sleep -Milliseconds 1000; StepDone
        if ($ids.Count -ge 32) { Mark; Leader 'b'; Start-Sleep -Milliseconds 100; Tap ([byte][char]$there); Tap ([byte][char]'X'); Start-Sleep -Milliseconds 400; if (OverlayVisible) { Tap $ESC }; StepDone }
        Mark; Leader 'b'; Start-Sleep -Milliseconds 100; Down $SHIFT; Tap ([byte][char]'X'); Start-Sleep -Milliseconds 40; Up $SHIFT; Start-Sleep -Milliseconds 300; if (OverlayVisible) { Tap $ESC }; StepDone
        FocusTarget; Leader 'wt'; Start-Sleep -Milliseconds 300; Leader 'wt'; StepDone
        Leader 'wz'; Start-Sleep -Milliseconds 900; Tap ([byte][char]'6'); Start-Sleep -Milliseconds 500; Tap ([byte][char]'2'); Start-Sleep -Milliseconds 700; if ((Active) -ne $tutor) { Tap $ESC }
        Check 'the lesson with two windows sees all of it' (WaitFor { (Lines $learned) -contains 'lesson together' })
        Check 'and leaves no window behind' ([W.U]::FindWindow('wJumpPractice', [NullString]::Value) -eq 0 -and -not (OnTop $tutor))
        FocusTarget; Leader 'wK'; Start-Sleep -Milliseconds 500 # or the next one is out of view
        ClickIn 'Start: Notifications and the clock'
        if ($canCopy) { Start-Sleep -Milliseconds 1500; Leader 'C'; Start-Sleep -Milliseconds 1500; FocusTarget; Leader 'i'; Start-Sleep -Milliseconds 500; Guard; Down $CTRL; Tap ([byte][char]'V'); Up $CTRL; StepDone } else { ClickIn 'Skip this step' }
        $n = ShownCount; Leader 'H'; if (WaitFor { (ShownCount) -gt $n } 3000) { Tap $ESC; StepDone } else { ClickIn 'Skip this step' }
        FocusTarget; $n = ShownCount; Leader 'u'; if (WaitFor { (ShownCount) -gt $n } 2500) { Start-Sleep -Milliseconds 300; Tap $ESC } else { ClickIn 'Skip this step' }
        Check 'the lesson about notifications sees them' (WaitFor { (Lines $learned) -contains 'lesson notices' })
        FocusTarget; Start-Sleep -Milliseconds 300
    }
    [void][W.U]::PostMessage($tutor, 0x10, 0, 0)
    Check 'the tutor closes' (WaitFor { -not [W.U]::IsWindow($tutor) })
    # The second entry of the menu of the tray icon, as if that was right-clicked.
    [void][W.U]::PostMessage([W.U]::FindWindow('wJumpOverlay', [NullString]::Value), 0x8014, 0, 0x205)
    function OpenMenu { # other programs keep hidden ones
        for ($m = [IntPtr]::Zero; ($m = [W.U]::FindWindowEx(0, $m, '#32768', [NullString]::Value)) -ne 0;) { if ([W.U]::IsWindowVisible($m)) { return $m } }
    }
    # "p" for "Practise", sent to the menu itself. Arrows would start at the entry under the mouse, and could reach "Quit".
    if (WaitFor { $script:menu = OpenMenu; $menu }) { Start-Sleep -Milliseconds 150; [void][W.U]::PostMessage($menu, 0x102, 0x70, 0) }
    Check 'the tray icon opens it too' (WaitFor { $script:tutor = [W.U]::FindWindow('wJumpTutor', [NullString]::Value); $tutor -ne 0 } 8000)
    #endregion
}
finally {
    if ($tutor -ne 0) { [void][W.U]::PostMessage($tutor, 0x10, 0, 0) }
    if ($second -and -not $second.HasExited) { $second.Kill() }
    if ($third -and -not $third.HasExited) { $third.Kill() }
    if ($clipText) { Set-Clipboard $clipText } elseif ($canCopy) { [Windows.Forms.Clipboard]::Clear() }
    if ($app) { Check 'no Shift, Ctrl, Alt or Win key stays down' (-not @(0xA0..0xA5 + 0x5B, 0x5C | Where-Object { [W.U]::GetAsyncKeyState($_) -lt 0 })); if (-not $app.HasExited) { & $Exe --quit | Out-Null; Check '--quit stops the app' ($app.WaitForExit(2000)); if (-not $app.HasExited) { $app.Kill() } } } # only ours: one of the user may be running
    if ($target -and -not $target.HasExited) { $target.Kill() }
    [void][W.U]::SetCursorPos($old.X, $old.Y)
    if ([Console]::CapsLock -ne $capsLock) { Tap $CAPS } # wJump is gone, so this is the usual CapsLock
    '--- wJump log'; Lines $log
    '--- events'; Lines $events
    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction Ignore
}
exit $script:failed
