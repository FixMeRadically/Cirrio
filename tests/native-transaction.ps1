# Run only against locally built artifacts. Simulate an existing Native installation.
$ErrorActionPreference='Stop'
$dist=(Resolve-Path "$PSScriptRoot/../dist").Path
$base=Join-Path $dist ("test-update-"+[guid]::NewGuid())
$live=Join-Path $base 'Programs\CirrioNativePreview'
$stage="$live.stage-test"
$state=Join-Path $base 'CirrioNative\Updates'
$profile=Join-Path $base 'CirrioNative\Preview'
$setup=Join-Path $dist 'Cirrio-Native-Preview.exe'
$helper=Join-Path $dist 'cirrio_update.exe'
$m=Get-Content "$dist/native-preview.json" -Raw | ConvertFrom-Json
if ((Get-FileHash $setup).Hash -cne $m.installer -or
    (Get-FileHash $helper).Hash -cne $m.files.'cirrio_update.exe') { throw 'Stale package' }
function Invoke-Deploy([int]$code) {
    $job=Start-Process -FilePath $helper -ArgumentList "--deploy ""$stage"" ""$setup""" -Wait -WindowStyle Hidden -PassThru -Environment @{LOCALAPPDATA=$base}
    if ($job.ExitCode -ne $code) {throw "Deployment exit $($job.ExitCode), expected $code"}
}
New-Item -ItemType Directory -Path $live,$state,$profile -Force | Out-Null
Set-Content "$profile/marker" 'untouched' -NoNewline
Set-Content "$live/cirrio_native.exe" 'original' -NoNewline
Set-Content "$live/cirrio_controller.dll" 'original' -NoNewline
@{version='0.4.5';chromium=$m.chromium;revision=9} | ConvertTo-Json | Set-Content "$state/installed.json" -Encoding utf8NoBOM
$job=Start-Process -FilePath $setup -ArgumentList "/S /D=$stage" -Wait -WindowStyle Hidden -PassThru
if ($job.ExitCode) {throw "Stage exit $($job.ExitCode)"}
Set-Content "$stage/cirrio_update.exe" 'incomplete'
Invoke-Deploy 1
if ((Get-Content "$live/cirrio_native.exe" -Raw) -cne 'original') {throw 'Corrupt install changed live app'}
Copy-Item -LiteralPath $helper -Destination $stage -Force
Invoke-Deploy 0
$new=Get-Content "$state/installed.json" -Raw | ConvertFrom-Json
if ($new.version -ne $m.version -or $new.installer -cne $m.installer -or
    (Get-Content "$profile/marker" -Raw) -cne 'untouched' -or
    (Get-Content "$state/previous.json" -Raw | ConvertFrom-Json).version -ne '0.4.5' -or
    (Test-Path -LiteralPath "$state/pending")) {throw 'Transaction mismatch'}
if (!(Resolve-Path $base).Path.StartsWith("$dist\test-update-") -or
    (Get-Item $base).Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {throw 'Invalid test root'}
Remove-Item -LiteralPath $base -Recurse -Force
"Corruption refused, upgrade to $($new.version) and profile retention passed"
