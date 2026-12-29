$ErrorActionPreference = 'Stop'
. "$PSScriptRoot/../scripts/native-deployment.ps1"
function Assert-NativeRejected([scriptblock]$Action, [string]$Expected) {
    try { & $Action } catch { if ($_.Exception.Message -ceq $Expected) { return }; throw }
    throw "Expected $Expected"
}
if ((Test-CirrioPreviewVersion '159.0.1.10' '159.0.1.9') -or
    (Test-CirrioPreviewVersion '159.0.1.10' '159.0.1.10') -or
    !(Test-CirrioPreviewVersion '159.0.1.9' '159.0.1.10')) { throw 'Incorrect version ordering' }
Assert-NativeRejected { Test-CirrioPreviewVersion '159.0.1.10' '160.1.0' } 'Incomplete engine version'
if (!(Test-CirrioPreviewVersion '159.0.1.10' '159.0.1.10' 1 2) -or
    (Test-CirrioPreviewVersion '159.0.1.10' '159.0.1.10' 2 1) -or
    (Test-CirrioPreviewVersion '159.0.1.10' '159.0.1.9' 1 999)) { throw 'Shell revision rollback' }
$releases = @('native-159.0.1.10-r10','native-159.0.1.10-r9','native-159.0.1.11-r30',
    'native-159.0.1.10-r11-suffix','native-159.0.1.10-r012') | ForEach-Object {
    [pscustomobject]@{tagName=$_;isDraft=$false;isPrerelease=$true}
}
if ((Get-CirrioPreviewRevision '159.0.1.10' $releases) -ne 10) { throw 'Wrong Preview tag' }
$root = New-Item -ItemType Directory -Path (Join-Path ([IO.Path]::GetTempPath()) "native-deploy-$([guid]::NewGuid())")
$live = Join-Path $root.FullName 'Live'
$stage = Join-Path $root.FullName 'Stage'
$backup = Join-Path $root.FullName 'Backup'
$installer = Join-Path $root.FullName 'fixture.bin'
try {
    [IO.File]::WriteAllText($installer, 'test')
    $hash = (Get-FileHash $installer).Hash
    $package = [pscustomobject]@{
        chromium='159.0.1.10'; commit=('a'*40); installer=$hash
        files=[pscustomobject]@{'cirrio_native.exe'=$hash; 'cirrio_controller.dll'=$hash}
    }
    Assert-CirrioPreviewPackage $package $package.chromium $package.commit $installer
    Assert-NativeRejected { Assert-CirrioPreviewPackage $package $package.chromium ('b'*40) $installer } 'Native installer mismatch'
    $package.files | Add-Member -NotePropertyName '../escape.dll' -NotePropertyValue $hash
    Assert-NativeRejected { Assert-CirrioPreviewPackage $package $package.chromium $package.commit $installer } 'Invalid payload'
    [IO.File]::WriteAllText($installer, 'changed')
    Assert-NativeRejected { Assert-CirrioPreviewPackage $package $package.chromium $package.commit $installer } 'Native installer mismatch'
    $null = [IO.Directory]::CreateDirectory($live)
    $null = [IO.Directory]::CreateDirectory($stage)
    [IO.File]::WriteAllText("$live/marker",'old')
    [IO.File]::WriteAllText("$stage/marker",'new')
    Assert-NativeRejected { Switch-CirrioPreview $live $stage $backup { throw 'Disk full' } } 'Disk full'
    if ([IO.File]::ReadAllText("$live/marker") -ne 'old' -or (Test-Path $backup)) { throw 'Rollback failed' }
    Switch-CirrioPreview $live $stage $backup {}
    if ([IO.File]::ReadAllText("$live/marker") -ne 'new' -or
        [IO.File]::ReadAllText("$backup/marker") -ne 'old') { throw 'Deployment failed' }
    foreach ($step in 'renamed','swapped','committed') {
        $id = [guid]::NewGuid().ToString()
        $journal = $root.FullName
        $pending = Join-Path $journal "$id.part"
        [IO.File]::WriteAllText($pending,'new')
        Start-CirrioDeploymentJournal $journal $id
        [IO.Directory]::Move($live,"$live.backup-$id")
        if ($step -ne 'renamed') {
            [IO.Directory]::Move($backup,$live)
            if ($step -eq 'committed') { [IO.File]::Delete($pending) }
        }
        Repair-CirrioDeployment $journal $live
        Repair-CirrioDeployment $journal $live
        $want = if ($step -eq 'committed') {'old'} else {'new'}
        if ([IO.File]::ReadAllText("$live/marker") -ne $want) { throw "Recovery failed $step" }
        if ($step -eq 'swapped') { [IO.Directory]::Move("$live.stage-$id",$backup) }
        if ($step -eq 'committed') { [IO.Directory]::Move("$live.backup-$id",$backup) }
        [IO.File]::Delete($pending)
    }
} finally {
    foreach ($directory in $live,$stage,$backup) {
        if (Test-Path -LiteralPath $directory) {
            [IO.File]::Delete("$directory/marker")
            [IO.Directory]::Delete($directory)
        }
    }
    [IO.File]::Delete($installer)
    $root.Delete()
}
'Native deployment tests passed'
