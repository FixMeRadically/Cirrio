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
