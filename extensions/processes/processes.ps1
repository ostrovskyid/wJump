# Enter asks an app to close, so it can still save. Shift+Enter ends it at once.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
if ($env:WJUMP -eq 'run') {
    $what, $id = [Console]::In.ReadToEnd().Trim() -split ' '
    $process = Get-Process -Id $id -ErrorAction SilentlyContinue
    if (!$process) { 'It is gone already'; exit }
    if ($what -eq 'end') { Stop-Process -InputObject $process -Force; "Ended $($process.Name)"; exit }
    if ($process.CloseMainWindow()) { "Asked $($process.Name) to close" } else { "$($process.Name) has no window. Shift+Enter ends it" }
    exit
}
$own = (Get-Process -Id $PID).SessionId
Get-Process | Where-Object { $_.SessionId -eq $own -and $_.Id -ne $PID } | Sort-Object WorkingSet64 -Descending | ForEach-Object {
    "$($_.Name)`t$([int]($_.WorkingSet64 / 1MB)) MB   $($_.Id)`trun close $($_.Id)`trun end $($_.Id)"
}
