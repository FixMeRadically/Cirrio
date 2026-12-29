$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../scripts/native-pin.ps1"
$pin = Read-CirrioPin "$PSScriptRoot/../engine/chromium.json"
$temp = Join-Path ([IO.Path]::GetTempPath()) "cirrio-native-$([guid]::NewGuid()).json"
$update = "$PSScriptRoot/../scripts/update-chromium-native.ps1"
function Assert-Rejected([scriptblock]$Action, [string]$Expected) {
    try { & $Action } catch { if ($_.Exception.Message -like "$Expected*") { return }; throw }
    throw "Expected rejection: $Expected"
}
# No network or local git state needed.
function Invoke-RestMethod {
    return @{releases=@(
        @{version='100.0.0.99';fraction=0.1},
        @{version='100.0.0.10';fraction=0.5},
        @{version='100.0.0.9';fraction=0.4},
        @{version='101.0.0.1';fraction=1;serving=@{endTime='ended'}}
    )}
}
function git {
    $global:LASTEXITCODE = 0
    $ref = $args[-1]
    if ($ref -ceq 'refs/tags/100.0.0.9') { return ('a'*40 + [char]9 + $ref) }
    return ('b'*40 + [char]9 + $ref + $suffix)
}
try {
    foreach ($pair in @(
        @{channel='beta'},@{status='release'},@{target='content_shell'},@{platform='other'},@{previewRevision=0},
        @{source='https://invalid.example'},@{commit='bad'},@{version='100.0.0.9-invalid'}
    )) {
        $fake = $pin.psobject.Copy()
        foreach ($key in $pair.Keys) { $fake.$key = $pair[$key] }
        $fake | ConvertTo-Json | Set-Content $temp
        Assert-Rejected { & $update -Manifest $temp } 'Invalid'
    }
    $pin.version = '100.0.0.9'
    $pin.commit = 'a'*40
    $pin | ConvertTo-Json | Set-Content $temp
    $suffix = '-wrong'
    Assert-Rejected { & $update -Manifest $temp } 'Cannot verify'
    if ((Read-CirrioPin $temp).version -ne $pin.version) { throw 'Failed update changed the pin' }
    $suffix = ''
    & $update -Manifest $temp
    $new = Read-CirrioPin $temp
    if ($new.version -ne '100.0.0.10' -or $new.commit -ne ('b'*40)) { throw 'Wrong stable pin' }
    $new.version = '102.0.0.1'
    $new | ConvertTo-Json | Set-Content $temp
    & $update -Manifest $temp
    if ((Read-CirrioPin $temp).version -ne $new.version) { throw 'Rollback accepted' }
} finally { Remove-Item -LiteralPath $temp -Force -ErrorAction SilentlyContinue }
'Native Chromium manifest checks passed.'
