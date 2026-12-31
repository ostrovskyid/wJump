# Enter opens it in the browser, Shift+Enter marks it as read.
[Console]::OutputEncoding = [Text.Encoding]::UTF8
if ($env:WJUMP -eq 'run') {
    $what, $id = [Console]::In.ReadToEnd().Trim() -split ' '
    if ($id -notmatch '^\d+$') { exit 1 }
    gh api --method PATCH "notifications/threads/$id" --silent
    if ($LASTEXITCODE -eq 0) { 'Marked as read' }
    exit $LASTEXITCODE
}
$answer = gh api 'notifications?per_page=50'
if ($LASTEXITCODE) { exit 1 }
$all = @($answer | ConvertFrom-Json | ForEach-Object { $_ })
if (!$all) { "Nothing new`t`topen https://github.com/notifications" }
foreach ($n in $all) {
    $page = "$($n.subject.url)" -replace '^https://api\.github\.com/repos/', 'https://github.com/' -replace '/pulls/(\d+)$', '/pull/$1' -replace '/commits/', '/commit/'
    # Releases and builds have an address that only programs can read.
    if ($page -notmatch '/(issues|pull|commit)/\w+$') { $page = $n.repository.html_url }
    "$($n.subject.title -replace '\s+', ' ')`t$($n.repository.full_name)`topen $page`trun read $($n.id)"
}
