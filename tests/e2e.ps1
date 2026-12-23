# End-to-end test: real hotkey, real keystrokes, real clicks, in a throwaway window.
# Keep hands off the keyboard and mouse while it runs (a few seconds).
param([string]$Exe = "$PSScriptRoot\..\target\release\wjump.exe")
$ErrorActionPreference = 'Stop'
Add-Type -Namespace W -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern void keybd_event(byte vk, byte scan, uint flags, System.UIntPtr extra);
[DllImport("user32.dll")] public static extern System.IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(System.IntPtr h);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern System.IntPtr FindWindow(string cls, string title);
[DllImport("user32.dll")] public static extern bool IsWindowVisible(System.IntPtr h);
[DllImport("user32.dll")] public static extern bool PostMessage(System.IntPtr h, uint msg, System.IntPtr w, System.IntPtr l);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern bool GetCursorPos(out System.Drawing.Point p);
'@ -ReferencedAssemblies System.Drawing.Primitives
$dir = Join-Path ([IO.Path]::GetTempPath()) "wjump-e2e-$PID"
[void](New-Item -ItemType Directory $dir)
$events = "$dir\events.txt"; $log = "$dir\wjump.log"; $config = "$dir\config.ini"
# Only the test window, so labels match what --dump prints.
Set-Content $config "taskbar = false`nother_windows = false`nocr_when_empty = false"
$CTRL = 0x11; $SHIFT = 0x10; $ESC = 0x1B; $TAB = 9; $SEMI = 0xBA; $SLASH = 0xBF; $SPACE = 0x20; $ENTER = 13; $DOWN = 0x28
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
    $script:target = Start-Process pwsh -PassThru -NoNewWindow -ArgumentList (@('-NoProfile', '-File', "`"$PSScriptRoot\target.ps1`"", '-Out', "`"$events`"") + $extra)
    if (-not (WaitFor { (Lines $events) -like 'hwnd:*' } 15000)) { throw 'test window did not open' }
    $script:hwnd = [IntPtr][long](@(Lines $events) -like 'hwnd:*')[0].Substring(5)
}
function FocusTarget {
    [void][W.U]::SetForegroundWindow($hwnd)
    [void](WaitFor { [W.U]::GetForegroundWindow() -eq $hwnd })
}
function OverlayVisible { [W.U]::IsWindowVisible([W.U]::FindWindow('wJumpOverlay', [NullString]::Value)) }

$old = [Drawing.Point]::Empty; [void][W.U]::GetCursorPos([ref]$old)
$target = $app = $null
try {
    OpenTarget
    $app = Start-Process $Exe -PassThru -ArgumentList '--config', "`"$config`"", '--log', "`"$log`""
    if (-not (WaitFor { (Lines $log) -contains 'ready' })) { throw 'wJump did not start (already running?)' }
    FocusTarget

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
    $more = [int][regex]::Match((@(Lines $log) -like 'shown Clickable*')[-1], 'elements=(\d+)').Groups[1].Value
    Check "changed settings apply at once, taskbar gets hints ($plain -> $more)" ($more -gt $plain)

    function NewTarget($kind) { $target.Kill(); [void]$target.WaitForExit(2000); Remove-Item -LiteralPath $events; OpenTarget $kind; FocusTarget; Guard }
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
}
finally {
    if ($app) { & $Exe --quit | Out-Null; Check '--quit stops the app' ($app.WaitForExit(2000)); if (-not $app.HasExited) { $app.Kill() } }
    if ($target -and -not $target.HasExited) { $target.Kill() }
    [void][W.U]::SetCursorPos($old.X, $old.Y)
    '--- wJump log'; Lines $log
    '--- events'; Lines $events
    Remove-Item -LiteralPath $dir -Recurse -Force -ErrorAction Ignore
}
exit $script:failed
