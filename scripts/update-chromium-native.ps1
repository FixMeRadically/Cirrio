param([string]$Manifest = "$PSScriptRoot/../engine/chromium.json")
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/native-pin.ps1"
$data = Read-CirrioPin $Manifest
if ((Get-CirrioTag $data.version) -cne $data.commit) { throw 'Current pin does not match the official tag' }
$version = Get-CirrioBroadRelease
if ($version -le [version]$data.version) { "Chromium $($data.version) is current"; return }
$data.commit = Get-CirrioTag $version
$data.version = "$version"
$temp = "$Manifest.$PID.part"
try {
    $data | ConvertTo-Json | Set-Content -LiteralPath $temp -Encoding utf8
    $null = Read-CirrioPin $temp
    Move-Item -LiteralPath $temp -Destination $Manifest -Force
} finally {
    if (Test-Path -LiteralPath $temp) { Remove-Item -LiteralPath $temp }
}
"Prepared Chromium $version $($data.commit)"
