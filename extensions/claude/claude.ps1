# The last 30 sessions. Enter goes on with one in a terminal, Shift+Enter opens its folder.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$folder = Join-Path $env:USERPROFILE '.claude\projects'
function Read-Session($file) {
    $title = $where = $null
    foreach ($line in [IO.File]::ReadLines($file.FullName) | Select-Object -First 400) {
        if (!$line.Contains('"type":"user"')) { continue }
        try { $entry = $line | ConvertFrom-Json } catch { continue }
        if (!$where -and $entry.cwd) { $where = $entry.cwd }
        if (!$title -and $entry.type -eq 'user' -and !$entry.isMeta) {
            $said = $entry.message.content
            if ($said -isnot [string]) { $said = ($said | Where-Object type -eq 'text' | Select-Object -First 1).text }
            if ($said -and $said -notmatch '^\s*<') { $title = ($said -replace '\s+', ' ').Trim() }
        }
        if ($title -and $where) { break }
    }
    if (!$title) { $title = '(no title)' }
    if ($title.Length -gt 90) { $title = $title.Substring(0, 90) + '...' }
    @{ Title = $title; Where = $where }
}
if ($env:WJUMP -eq 'run') {
    $what, $id = [Console]::In.ReadToEnd().Trim() -split ' '
    if ($id -notmatch '^[\w-]+$') { exit 1 }
    $file = Get-ChildItem $folder -Filter "$id.jsonl" -Recurse | Select-Object -First 1
    $where = (Read-Session $file).Where
    if (!(Test-Path -LiteralPath $where)) { 'Its folder is gone'; exit }
    if ($what -eq 'folder') { Start-Process explorer.exe "`"$where`""; exit }
    Start-Process powershell -WorkingDirectory $where -ArgumentList '-NoExit', '-Command', "claude --resume $id"
    exit
}
Get-ChildItem $folder -Directory | Get-ChildItem -Filter *.jsonl -File | Sort-Object LastWriteTime -Descending | Select-Object -First 30 | ForEach-Object {
    $s = Read-Session $_
    if ($s.Where) { "$($s.Title)`t$(Split-Path $s.Where -Leaf), $($_.LastWriteTime.ToString('d MMM HH:mm'))`trun continue $($_.BaseName)`trun folder $($_.BaseName)" }
}
