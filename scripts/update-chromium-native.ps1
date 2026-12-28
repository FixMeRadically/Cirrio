param([string]$Manifest = "$PSScriptRoot\..\engine\chromium.json")
$ErrorActionPreference = 'Stop'
$data = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
$result = Invoke-RestMethod 'https://versionhistory.googleapis.com/v1/chrome/platforms/win64/channels/stable/versions/all/releases?filter=endtime%3Dnone&order_by=version%20desc&pageSize=100' -TimeoutSec 35
$candidate = @($result.releases | Where-Object { $_.version -match '^\d+\.\d+\.\d+\.\d+$' -and [double]$_.fraction -ge 0.5 -and !$_.serving.endTime } | Sort-Object version -Descending | Select-Object -First 1)
if (!$candidate) { throw 'No broad Chrome stable rollout' }
$version = $candidate.version
if ([version]$version -le [version]$data.version) { 'Chromium manifest is current'; exit 0 }
$line = git ls-remote $data.source "refs/tags/$version"
if ($LASTEXITCODE -or $line -notmatch '^[0-9a-f]{40}\s+refs/tags/') { throw "Stable Chromium tag $version is unavailable" }
$commit = ($line -split '\s+')[0]
$next = [ordered]@{channel='stable';version=$version;source=$data.source;commit=$commit;target='content_shell';platform='windows-x64';status='proof-only'}
$temp = "$Manifest.$PID.part"
$next | ConvertTo-Json | Set-Content -LiteralPath $temp -Encoding utf8
Move-Item -LiteralPath $temp -Destination $Manifest -Force
"Prepared Chromium $version $commit from broad stable rollout"
