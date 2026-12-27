param([switch]$AllowOlder)
$ErrorActionPreference = 'Stop'
Set-Location "$PSScriptRoot/.."
$build = Get-Content scripts/build.ps1 -Raw
$match = [regex]::Match($build, 'cef_binary_([^_]+)_windows64_minimal')
if (!$match.Success) { throw 'CEF archive pin is missing from scripts/build.ps1' }
$pinned = $match.Groups[1].Value
$parts = $pinned -split '\+chromium-'
if ($parts.Count -ne 2) { throw "Invalid CEF pin $pinned" }
$pinnedChromium = [version]$parts[1]
$index = Invoke-RestMethod 'https://cef-builds.spotifycdn.com/index.json'
$stable = @($index.windows64.versions | Where-Object channel -eq 'stable' | ForEach-Object {
    [pscustomobject]@{
        CEF = $_.cef_version
        Chromium = [version]$_.chromium_version
        Archive = ($_.files | Where-Object { $_.type -eq 'minimal' } | Select-Object -First 1).name
        Sha1 = ($_.files | Where-Object { $_.type -eq 'minimal' } | Select-Object -First 1).sha1
    }
} | Sort-Object Chromium -Descending)
if (!$stable) { throw 'Official CEF index returned no stable Windows x64 builds' }
$latest = $stable[0]
"Pinned CEF $pinned, Chromium $pinnedChromium"
"Latest stable CEF $($latest.CEF), Chromium $($latest.Chromium)"
if ($latest.Chromium -gt $pinnedChromium -and !$AllowOlder) {
    throw "Pinned CEF is behind stable. Update scripts/build.ps1 and verify Rust bindings before release."
}
if ($latest.Chromium -eq $pinnedChromium -and $latest.CEF -ne $pinned) {
    Write-Warning "Another stable CEF patch is available for the same Chromium branch: $($latest.CEF)"
}
if ($latest.Chromium -le $pinnedChromium) { 'CEF pin is not behind the official stable Windows x64 index.' }
