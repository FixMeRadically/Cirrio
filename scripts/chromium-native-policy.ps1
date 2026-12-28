param([string]$Manifest = "$PSScriptRoot\..\engine\chromium.json",[switch]$VerifySource)
$ErrorActionPreference = 'Stop'
$data = Get-Content -LiteralPath $Manifest -Raw | ConvertFrom-Json
if ($data.channel -ne 'stable' -or $data.platform -ne 'windows-x64' -or
    $data.target -ne 'content_shell' -or $data.status -notin 'proof-only','candidate') { throw 'Invalid native Chromium manifest' }
if ($data.version -notmatch '^\d+\.\d+\.\d+\.\d+$' -or $data.commit -notmatch '^[0-9a-f]{40}$' -or
    $data.source -ne 'https://chromium.googlesource.com/chromium/src.git') { throw 'Invalid Chromium version, source or commit' }
$result = Invoke-RestMethod 'https://versionhistory.googleapis.com/v1/chrome/platforms/win64/channels/stable/versions/all/releases?filter=endtime%3Dnone&order_by=version%20desc&pageSize=100' -TimeoutSec 35
$live = @($result.releases | Where-Object { $_.version -match '^\d+\.\d+\.\d+\.\d+$' -and [double]$_.fraction -ge 0.5 -and !$_.serving.endTime } | Sort-Object version -Descending)
if (!$live) { throw 'No broad Chrome stable rollout' }
$broad = [version]$live[0].version
"Pinned Chromium $($data.version) $($data.commit)"
"Broad Chrome stable $broad"
if ($VerifySource) {
    $tag = git ls-remote $data.source "refs/tags/$($data.version)"
    if ($LASTEXITCODE -or $tag -notmatch $data.commit) { throw 'Pinned SHA does not match the official Chromium stable tag' }
    'Official Gitiles tag and SHA confirmed'
}
if ($broad -gt [version]$data.version) {
    if ($env:GITHUB_ACTIONS) { Write-Output "::warning::Chromium engine is behind broad Chrome stable $broad" }
    else { Write-Warning "Chromium engine is behind broad Chrome stable $broad" }
}
