param([switch] $Stay)
$ErrorActionPreference = 'Stop'
$file = Join-Path $env:TEMP 'wjump-awake'
if ($Stay) {
    # The file is there for as long as this runs: Windows deletes it with the process, whatever ends it.
    $open = [IO.FileStream]::new($file, [IO.FileMode]::Create, [IO.FileAccess]::Write, [IO.FileShare]'ReadWrite, Delete', 64, [IO.FileOptions]::DeleteOnClose)
    $id = [Text.Encoding]::ASCII.GetBytes("$PID")
    $open.Write($id, 0, $id.Length); $open.Flush()
    $power = Add-Type -PassThru -Name Power -Namespace Awake -MemberDefinition '[DllImport("kernel32.dll")] public static extern uint SetThreadExecutionState(uint flags);'
    [void] $power::SetThreadExecutionState([uint32] 2147483651) # go on until told otherwise: system and screen
    Start-Sleep -Seconds (12 * 3600) # in case it is forgotten
    exit
}
$id = 0
if (Test-Path $file) {
    $reader = [IO.StreamReader]::new([IO.FileStream]::new($file, 'Open', 'Read', 'ReadWrite, Delete'))
    $id = [int] $reader.ReadToEnd(); $reader.Close()
}
if ($id -and (Get-Process -Id $id -ErrorAction SilentlyContinue).Name -eq 'powershell') {
    Stop-Process -Id $id
    'The PC may sleep again'
} else {
    Start-Process powershell -WindowStyle Hidden -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', "`"$PSCommandPath`"", '-Stay'
    'The PC stays awake for 12 hours'
}
