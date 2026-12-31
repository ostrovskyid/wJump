$count = gh api 'notifications?per_page=50' --jq length
if ($LASTEXITCODE) { exit 1 }
if ([int] $count) { "GitHub $count" }
