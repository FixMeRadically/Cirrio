$ErrorActionPreference='Stop'
. "$PSScriptRoot/../scripts/engine-policy.ps1"
function New-TestBuild([string]$Cef,[string]$Chromium,[string]$Channel='stable') {
    $id="$Cef+g123abcd+chromium-$Chromium"
    @{channel=$Channel;cef_version=$id;chromium_version=$Chromium;files=@(@{
        type='minimal';name="cef_binary_${id}_windows64_minimal.tar.bz2"
    })}
}
function Assert-Rejection([scriptblock]$Test,[string]$Message) {
    try { & $Test } catch { if ($_.Exception.Message -like "$Message*") {return}; throw }
    throw "Expected rejection: $Message"
}
$current=New-TestBuild '158.1.10' '158.0.8127.108'
$prior=New-TestBuild '158.1.9' '158.0.8127.108'
$index=@{windows64=@{versions=@(
    @{channel='stable';cef_version='3.3683.1920.g9f41a27';chromium_version='73.0.3683.75'}
    (New-TestBuild '99.12.3' '99.0.1.1')
    (New-TestBuild '160.0.1' '160.0.1.1' 'beta')
    $prior
    $current
)}}
$top=Get-CirrioStableEngine $index
Test-CirrioEnginePin $current.cef_version $top
Assert-Rejection {Test-CirrioEnginePin $prior.cef_version $top} 'CEF pin differs'
Assert-Rejection {Test-CirrioEnginePin '158.1.10+gabcdef+chromium-158.0.8127.108' $top} 'CEF pin differs'
$current.files=@()
Assert-Rejection {Get-CirrioStableEngine $index} 'No matching minimal archive'
$current.chromium_version='invalid'
Assert-Rejection {Get-CirrioStableEngine $index} 'Unexpected stable'
Assert-Rejection {Get-CirrioStableEngine @{}} 'No matching minimal archive'
Write-Output 'Stable channel, version order, CEF patch, build identity and invalid index checks passed.'
$rows = @(
    @{version='160.0.8195.45';fraction=0}
    @{version='160.0.8195.44';fraction=0.01}
    @{version='159.0.8154.113';fraction=0.99}
    @{version='161.0.1.1';fraction=1;serving=@{endTime='2026-12-01T00:00:00Z'}}
)
$r=Get-CirrioChromeRollout $rows
if ($r.Wide.Version.ToString() -ne '159.0.8154.113' -or $r.Latest.Version.ToString() -ne '160.0.8195.44'){throw 'Rollout classification failed'}
Assert-Rejection {Get-CirrioChromeRollout @($rows[0])} 'No active'
Assert-Rejection {Get-CirrioChromeRollout @(@{version='160.0.0.0';fraction=2})} 'Invalid Chrome'
'Chrome rollout checks passed.'
