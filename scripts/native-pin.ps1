. "$PSScriptRoot/engine-policy.ps1"

function Read-CirrioPin([string]$Path) {
    $data = Get-Content -LiteralPath $Path -Raw | ConvertFrom-Json
    $expected = @{
        source = 'https://chromium.googlesource.com/chromium/src.git'
        channel = 'stable'
        platform = 'windows-x64'
        target = 'cirrio_native'
        status = 'proof-only'
    }
    foreach ($key in $expected.Keys) {
        if ($data.$key -isnot [string] -or $data.$key -cne $expected[$key]) { throw "Invalid $key" }
    }
    if (($data.previewRevision -isnot [long] -and $data.previewRevision -isnot [int]) -or $data.previewRevision -lt 1 -or $data.previewRevision -gt 999999) {
        throw 'Invalid Preview revision'
    }
    if ($data.version -isnot [string] -or $data.version -cnotmatch '\A[0-9]+(\.[0-9]+){3}\z' -or
        ([version]$data.version).ToString() -cne $data.version -or
        $data.commit -isnot [string] -or $data.commit -cnotmatch '\A[0-9a-f]{40}\z') {
        throw 'Invalid version or commit'
    }
    return $data
}

function Get-CirrioTag([version]$Version) {
    $ref = "refs/tags/$Version"
    $rows = @(git ls-remote --refs --exit-code 'https://chromium.googlesource.com/chromium/src.git' $ref)
    if ($LASTEXITCODE -or $rows.Count -ne 1 -or
        $rows[0] -cnotmatch ('\A([0-9a-f]{40})\t' + [regex]::Escape($ref) + '\z')) {
        throw "Cannot verify official Chromium tag $Version"
    }
    return $Matches[1]
}

function Get-CirrioBroadRelease {
    $response = Invoke-RestMethod 'https://versionhistory.googleapis.com/v1/chrome/platforms/win64/channels/stable/versions/all/releases?filter=endtime%3Dnone&order_by=version%20desc&pageSize=100' -TimeoutSec 35
    if ($response.nextPageToken) { throw 'Incomplete release list' }
    $wide = (Get-CirrioChromeRollout -Releases $response.releases).Wide
    if (!$wide) { throw 'No broad Chrome stable rollout' }
    return $wide.Version
}
