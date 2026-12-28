param([string]$Manifest = "$PSScriptRoot/../engine/chromium.json",[switch]$VerifySource)
$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/native-pin.ps1"
$data = Read-CirrioPin $Manifest
if ($VerifySource -and (Get-CirrioTag $data.version) -cne $data.commit) {
    throw 'Pinned SHA does not match the official Chromium stable tag'
}
"Pinned Chromium $($data.version) $($data.commit)"
$broad = Get-CirrioBroadRelease
"Broad Chrome stable $broad"
if ($broad -gt [version]$data.version) { Write-Warning "Update available: $broad" }
