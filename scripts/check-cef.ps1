param([switch]$CompareChrome)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/engine-policy.ps1"
$build = Get-Content "$PSScriptRoot/build.ps1" -Raw
$match = [regex]::Match($build, 'cef_binary_([^_]+)_windows64_minimal')
if (!$match.Success) { throw 'CEF archive pin is missing from scripts/build.ps1' }
$pinned = $match.Groups[1].Value
$parts = $pinned -split '\+chromium-'
if ($parts.Count -ne 2) { throw "Invalid CEF pin $pinned" }
$pinnedChromium = [version]$parts[1]
$index = Invoke-RestMethod 'https://cef-builds.spotifycdn.com/index.json' -TimeoutSec 90
$latest = Get-CirrioStableEngine $index
$report = @("Pinned CEF $pinned","Latest stable CEF $($latest.CEF)")
$report
if ($CompareChrome) {
    $result = Invoke-RestMethod 'https://versionhistory.googleapis.com/v1/chrome/platforms/win64/channels/stable/versions?pageSize=1&order_by=version%20desc' -TimeoutSec 35
    $value = $result.versions[0].version
    if ($value -notmatch '^\d+\.\d+\.\d+\.\d+$') {throw 'Invalid Chrome version data'}
    $message = "Chrome stable for Windows x64: $value. Embedded Chromium: $pinnedChromium."
    $message
    if ([version]$value -gt $pinnedChromium) {
        $message += ' Chrome is ahead. Review upstream fixes even if the CEF pin is current.'
        if ($env:GITHUB_ACTIONS) { Write-Output "::warning::$message" }
        else { Write-Warning $message }
    }
    if ($env:GITHUB_STEP_SUMMARY) {
        @($report + $message) | Add-Content -LiteralPath $env:GITHUB_STEP_SUMMARY
    }
}
Test-CirrioEnginePin $pinned $latest
'Exact stable Windows x64 CEF pin confirmed.'
