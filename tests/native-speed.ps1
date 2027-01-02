# Compare the first navigation immediately after home becomes accessible and
# after an idle interval. Each sample starts a new process and test profile.
param(
    [string]$Browser = 'D:\CirrioEngine\checkout\src\out\CirrioNative\cirrio_native.exe',
    [ValidateRange(1,100)][int]$Pairs = 3,
    [ValidateRange(1,5000)][int]$IdleMs = 1000
)
$ErrorActionPreference = 'Stop'
function Get-Quantile([int[]]$Values, [double]$Fraction) {
    $sorted = @($Values | Sort-Object)
    if ($Fraction -eq 0.5 -and $sorted.Count % 2 -eq 0) {
        $mid = [int]($sorted.Count / 2)
        return ($sorted[$mid - 1] + $sorted[$mid]) / 2
    }
    $sorted[[int][math]::Ceiling($sorted.Count * $Fraction) - 1]
}
$results = foreach ($pair in 1..$Pairs) {
    $order = if ($pair % 2) { 0, $IdleMs } else { $IdleMs, 0 }
    foreach ($pause in $order) {
        $lines = & pwsh -NoLogo -NoProfile -File "$PSScriptRoot/chromium-native-smoke.ps1" -Browser $Browser -MeasureNavigation -SettleBeforeNavigationMs $pause
        if ($LASTEXITCODE) { throw "Navigation test failed in pair $pair, idle=$pause ms" }
        $data = $lines -join "`n"
        $paints = [regex]::Matches($data, 'FCP \(ms\): (\d+),(\d+),(\d+),(\d+)')
        if ($paints.Count -ne 12 -or $data -notmatch 'window=(\d+) ms, accessible search=(\d+) ms') {
            throw 'Incomplete navigation data'
        }
        $window = [int]$Matches[1]
        $homeMs = [int]$Matches[2]
        if ($data -notmatch 'home 1 request (\d+) ms') { throw 'Missing request marker' }
        $row = [pscustomobject]@{
            Idle = $pause
            Window = $window
            Home = $homeMs
            Request = [int]$Matches[1]
            Script = [int]$paints[0].Groups[1].Value
            Frame = [int]$paints[0].Groups[2].Value
            FirstFCP = [int]$paints[0].Groups[4].Value
            WarmFCP = @(1..11 | ForEach-Object { [int]$paints[$_].Groups[4].Value })
        }
        Write-Host "Pair $pair idle=$pause ms window=$window home=$homeMs request=$($row.Request) script=$($row.Script) rAF=$($row.Frame) FCP=$($row.FirstFCP)"
        $row
    }
}
foreach ($pause in 0,$IdleMs) {
    $group = @($results | Where-Object Idle -eq $pause)
    foreach ($metric in 'Window','Home','Request','Script','Frame','FirstFCP','WarmFCP') {
        $values = @($group | ForEach-Object { $_.$metric })
        [pscustomobject]@{
            IdleMs = $pause
            Metric = $metric
            N = $values.Count
            MedianMs = Get-Quantile $values 0.5
            P95Ms = if ($values.Count -ge 20) { Get-Quantile $values 0.95 }
        }
    }
}
