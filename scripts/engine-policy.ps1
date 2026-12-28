function Get-CirrioChromeRollout {
    param([Parameter(Mandatory)]$Releases)
    $live = foreach ($release in $Releases) {
        if ($release.version -notmatch '^\d+\.\d+\.\d+\.\d+$' -or
            $null -eq $release.fraction -or [double]$release.fraction -lt 0 -or [double]$release.fraction -gt 1) {
            throw 'Invalid Chrome rollout data'
        }
        if (!$release.serving.endTime -and $release.fraction -gt 0) {
            [pscustomobject]@{Version=[version]$release.version; Fraction=[double]$release.fraction}
        }
    }
    $wide = $live | Where-Object Fraction -ge 0.5 | Sort-Object Version -Descending | Select-Object -First 1
    $early = $live | Sort-Object Version -Descending | Select-Object -First 1
    if (!$early) {throw 'No active Chrome rollout'}
    [pscustomobject]@{Wide=$wide; Latest=$early}
}

function Get-CirrioStableEngine {
    param([Parameter(Mandatory)]$Index)
    $builds = foreach ($build in $Index.windows64.versions) {
        if ($build.channel -ne 'stable') { continue }
        $id = $build.cef_version
        $chromium = $build.chromium_version
        # CEF 3 used a different convention through Chromium 73.
        if ($id -match '^3\.\d+\.\d+\.g[0-9a-f]+$' -and $chromium -match '^\d+\.\d+\.\d+\.\d+$' -and
            ([version]$chromium).Major -le 73) {continue}
        if ($chromium -notmatch '^\d+\.\d+\.\d+\.\d+$' -or
            $id -notmatch '^\d+\.\d+\.\d+\+g[0-9a-f]+\+chromium-' -or
            ($id -split '\+chromium-')[1] -ne $chromium) {
            throw 'Unexpected stable CEF version data'
        }
        $archive = "cef_binary_${id}_windows64_minimal.tar.bz2"
        $file = $build.files | Where-Object { $_.type -eq 'minimal' -and $_.name -ceq $archive }
        [pscustomobject]@{
            CEF = $id
            Chromium = [version]$chromium
            Patch = [version]($id.Split('+')[0])
            Available = [bool]$file
        }
    }
    $top = $builds | Sort-Object Chromium,Patch -Descending | Select-Object -First 1
    if (!$top -or !$top.Available) {throw 'No matching minimal archive for latest stable Windows x64 CEF'}
    return $top
}

function Test-CirrioEnginePin {
    param([string]$Pinned, $Latest)
    if ($Pinned -cne $Latest.CEF) {
        throw "CEF pin differs from stable Windows x64 ($($Latest.CEF)). Check the Rust bindings, archive digest and sandbox before publishing."
    }
}
